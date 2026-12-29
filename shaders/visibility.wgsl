// Build current-frame depth bounds using a single dispatch. A value is
// the farthest depth covered by a block, including all uncovered pixels.
// Unsigned ordering is exact for nonnegative finite depth values.
@group(0) @binding(9) var scene_z:texture_depth_2d;
@group(0) @binding(10) var cells_out:texture_storage_2d<r32uint,write>;
@group(0) @binding(11) var tiles_out:texture_storage_2d<r32uint,write>;
var<workgroup> farthest:atomic<u32>;

@compute @workgroup_size(8,8,1)
fn depth_bounds(@builtin(global_invocation_id) id:vec3u,
                @builtin(workgroup_id) tile:vec3u,@builtin(local_invocation_index) lane:u32){
    let size=vec2i(textureDimensions(scene_z));
    let origin=vec2i(4u*id.xy);
    var z=0.;
    // The last block may be partial. Missing pixels outside the viewport
    // cannot contain a fragment, so they contribute zero.
    for(var y=0;y<4;y++){
        for(var x=0;x<4;x++){
            let p=origin+vec2i(x,y);
            z=max(z,textureLoad(scene_z,min(p,size-1),0));
        }
    }
    if all(origin<size){
        textureStore(cells_out,vec2i(id.xy),vec4u(bitcast<u32>(z)));
        atomicMax(&farthest,bitcast<u32>(z));
    }
    workgroupBarrier();
    if lane==0u {
        textureStore(tiles_out,vec2i(tile.xy),vec4u(atomicLoad(&farthest)));
    }
}

// The first five words have the layout of a GPU indexed indirect draw.
struct Dispatch {
    indices:u32, survivors:u32, first:u32, base:i32, start:u32,
    candidates:u32, spare:vec2u, center:vec4f, radius:vec4f,
}
@group(0) @binding(6) var<storage,read> height_field:array<u32>;
@group(0) @binding(12) var cells_in:texture_2d<u32>;
@group(0) @binding(13) var tiles_in:texture_2d<u32>;
@group(0) @binding(14) var<storage,read_write> visible:array<u32>;
@group(0) @binding(15) var<storage,read_write> batches:array<Dispatch>;

fn max4(v:vec4f)->f32{
    return max(max(v.x,v.y),max(v.z,v.w));
}

// Bound vertex deformation without sampling or filtering any terrain maps.
// The extrema of barycentric interpolation occur at control vertices.
// The cubic correction is bounded by min(0.054, 0.26 * lattice step).
fn ground_bounds(o:Object,center:vec3f,extent:vec3f,mode:u32)->vec2f{
    var y=center.y+vec2f(-extent.y,extent.y);
    let anchor=o.model[3].xyz;
    let land=objects[frame.land.x];
    let grid=land.model[0];
    let rounding=min(0.054,0.26*grid.z)*abs(land.emission.x);
    let clod=0.81*max4(abs(land.model[3]));
    let relief=abs(land.surface.y)*max4(max(abs(land.previous[0]),abs(1.-land.previous[0]))*abs(land.previous[1]));
    let imprint=select(0.,0.046,frame.land.w==2u);
    let residual=rounding+select(clod+relief+imprint,0.,mode==3u);
    if mode==1u {
        // Settling can compress a blade towards its pivot.
        if o.detail.z>0. { y.x=min(y.x,anchor.y); }
    }else{
        let cell=center.xz/grid.z+grid.w*0.5;
        let reach=extent.xz/grid.z+0.001;
        let lo=vec2u(clamp(floor(cell-reach),vec2f(0.),vec2f(grid.w)));
        let hi=vec2u(clamp(ceil(cell+reach),vec2f(0.),vec2f(grid.w)));
        // Very large conforming objects are always submitted.
        if any(hi-lo>vec2u(6u)){return vec2f(-1.e10,1.e10);}
        var bounds=vec2f(1.e15,-1.e15);
        let stride=u32(grid.w)+1u;
        for(var j=lo.y;j<=hi.y;j++){
            for(var i=lo.x;i<=hi.x;i++){
                let h=bitcast<f32>(height_field[5u*(i+j*stride)]);
                bounds=vec2f(min(bounds.x,h),max(bounds.y,h));
            }
        }
        let up=safe_unit(o.model[1].xyz);
        let pivot=dot(center-anchor,up);
        let spread=dot(extent,abs(up));
        y=bounds+o.detail.w+vec2f(min(pivot-spread,0.),max(pivot+spread,0.));
    }
    return y+vec2f(-residual,residual);
}

fn in_view(id:u32,mid:vec3f,radius:vec3f)->bool{
    let object=objects[id];
    // The bounds do not describe a deformed skeleton or a terrain tile.
    if object.flags.z!=0u || object.flags.y==1u {return true;}
    let m=object.model;
    var center=(m*vec4f(mid,1.)).xyz;
    var r=abs(m[0].xyz)*radius.x+abs(m[1].xyz)*radius.y+abs(m[2].xyz)*radius.z;
    let wind=abs(frame.weather.x*object.detail.z)*0.24*clamp(mid.y+radius.y,0.,1.);
    r+=vec3f(1.,0.06,0.55)*wind;
    let contact=(object.flags.w>>18u)&3u;
    if contact!=0u && frame.land.w!=0u {
        let y=ground_bounds(object,center,r,contact);
        center.y=(y.x+y.y)*0.5;
        r.y=(y.y-y.x)*0.5;
    }
    if any(vec3f(m[0].w,m[1].w,m[2].w)!=vec3f(0.)){r+=0.42;}
    r+=0.003+0.000001*abs(center);
    let h=frame.vp*vec4f(center,1.);
    let margin=abs(frame.vp[0])*r.x+abs(frame.vp[1])*r.y+abs(frame.vp[2])*r.z;
    let near=h.w-margin.w;
    if near<=frame.lens.w {return true;}
    // In this right-handed perspective projection, clip Z is monotone
    // affine in clip W. Both minima occur at the nearest corner.
    let front=(h.z-margin.z)/near-0.000003;
    let left=h.xy-margin.xy;
    let right=h.xy+margin.xy;
    let far=h.w+margin.w;
    let low=min(left/near,left/far);
    let high=max(right/near,right/far);
    let a=(vec2f(low.x,-high.y)*0.5+0.5)*frame.resolution.xy;
    let b=(vec2f(high.x,-low.y)*0.5+0.5)*frame.resolution.xy;
    let lo=vec2i(clamp(floor(a)-1.,vec2f(0.),frame.resolution.xy-1.));
    let hi=vec2i(clamp(ceil(b)+1.,vec2f(0.),frame.resolution.xy-1.));
    let coarse=any(hi-lo>=vec2i(24));
    let div=select(4,32,coarse);
    let start=lo/div;
    let end=hi/div;
    if any(end-start>=vec2i(9)){return true;}
    for(var y=start.y;y<=end.y;y++){
        for(var x=start.x;x<=end.x;x++){
            var z:u32;
            if coarse {z=textureLoad(tiles_in,vec2i(x,y),0).r;}
            else {z=textureLoad(cells_in,vec2i(x,y),0).r;}
            if front<=bitcast<f32>(z){return true;}
        }
    }
    return false;
}

// Each group owns one disjoint range. Compact in order to keep depth ties,
// selection IDs and alpha-tested silhouettes deterministic.
var<workgroup> votes:array<atomic<u32>,2>;
var<workgroup> length_in:u32;
@compute @workgroup_size(64,1,1)
fn compact(@builtin(workgroup_id) group:vec3u,@builtin(local_invocation_index) lane:u32){
    let batch=group.x;
    let start=batches[batch].start;
    let center=batches[batch].center.xyz;
    let radius=batches[batch].radius.xyz;
    if lane==0u {length_in=batches[batch].candidates;}
    let n=workgroupUniformLoad(&length_in);
    var written=0u;
    for(var base=0u;base<n;base+=64u){
        let active_id=base+lane;
        var id=0u;
        var keep=false;
        if active_id<n {
            id=visible[start+active_id];
            keep=in_view(id,center,radius);
        }
        let bit=1u<<(lane&31u);
        if keep {atomicOr(&votes[lane>>5u],bit);}
        workgroupBarrier();
        storageBarrier();
        let lo=atomicLoad(&votes[0]);
        let hi=atomicLoad(&votes[1]);
        let count=countOneBits(lo);
        let before=select(0u,count,lane>=32u)+countOneBits(select(lo,hi,lane>=32u)&(bit-1u));
        if keep {visible[start+written+before]=id;}
        written+=count+countOneBits(hi);
        workgroupBarrier();
        if lane<2u {atomicStore(&votes[lane],0u);}
        workgroupBarrier();
    }
    if lane==0u {batches[batch].survivors=written;}
}
