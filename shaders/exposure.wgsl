// The luminance axis spans -12 to +11 stops in the exposed linear image.
// Interpolate into adjacent slices so slowly moving ramps remain continuous.
const SLICES=24u;
@group(0) @binding(0) var image:texture_2d<f32>;
@group(0) @binding(1) var<storage,read_write> columns:array<vec4f>;
@group(0) @binding(2) var<storage,read_write> horizontal:array<vec4f>;
@group(0) @binding(3) var grid:texture_storage_3d<rgba16float,write>;

var<workgroup> weight:array<atomic<u32>,24>;
var<workgroup> value:array<atomic<u32>,24>;
var<workgroup> total:atomic<u32>;

fn address(cell:vec3u)->u32{
    let dims=textureDimensions(grid);
    return (cell.y*dims.x+cell.x)*SLICES+cell.z;
}
fn contribute(slice:u32,w:u32,x:u32){
    atomicAdd(&weight[slice],w);
    atomicAdd(&value[slice],w*x);
}

@compute @workgroup_size(16,16)
fn measure(@builtin(workgroup_id) tile:vec3u,@builtin(local_invocation_id) lane:vec3u,
           @builtin(local_invocation_index) index:u32) {
    let uv=(vec2f(tile.xy*16u+lane.xy)+0.5)/(vec2f(textureDimensions(grid).xy)*16.);
    let pixel=vec2u(uv*vec2f(textureDimensions(image)));
    let stop=clamp(textureLoad(image,pixel,0).a+12.,0.,23.);
    // 256 samples * 128 integer weights * 23 * 512 < 2^29.
    let fixed=u32(round(stop*512.));
    let fraction=u32(round(fract(stop)*128.));
    let lo=u32(stop);
    contribute(lo,128u-fraction,fixed);
    if fraction>0u{contribute(lo+1u,fraction,fixed);}
    atomicAdd(&total,fixed);
    workgroupBarrier();
    if index>=SLICES{return;}
    var pair=vec2f(0.);
    for(var dz=-4;dz<=4;dz++){
        let z=i32(index)+dz;
        if z>=0 && z<i32(SLICES){
            let gaussian=exp2(-0.34*f32(dz*dz));
            pair+=vec2f(f32(atomicLoad(&value[z]))/512.,f32(atomicLoad(&weight[z])))*gaussian;
        }
    }
    let mean=f32(atomicLoad(&total))/(512.*256.)-12.;
    columns[address(vec3u(tile.xy,index))]=vec4f((pair.x-12.*pair.y)/(256.*128.),pair.y/(256.*128.),mean,1.);
}

// A wide spatial average accompanies the edge-aware estimate in the same
// taps. Their mix suppresses halos in broad gradients such as mist.
fn taps(distance:i32)->vec4f{
    let k=exp2(vec2f(-0.117,-0.038)*f32(distance*distance));
    return k.xxyy;
}
@compute @workgroup_size(8,4,4)
fn across(@builtin(global_invocation_id) p:vec3u){
    let dims=textureDimensions(grid);
    if any(p>=dims){return;}
    var result=vec4f(0.);
    for(var i=-9;i<=9;i++){
        let x=clamp(i32(p.x)+i,0,i32(dims.x)-1);
        result+=columns[address(vec3u(u32(x),p.y,p.z))]*taps(i);
    }
    horizontal[address(p)]=result;
}
@compute @workgroup_size(8,4,4)
fn vertical(@builtin(global_invocation_id) p:vec3u){
    let dims=textureDimensions(grid);
    if any(p>=dims){return;}
    var result=vec4f(0.);
    for(var i=-9;i<=9;i++){
        let y=clamp(i32(p.y)+i,0,i32(dims.y)-1);
        result+=horizontal[address(vec3u(p.x,u32(y),p.z))]*taps(i);
    }
    // Preserve both the mass and the first moment through interpolation.
    textureStore(grid,p,vec4f(result.xy,result.z/result.w,1.));
}
