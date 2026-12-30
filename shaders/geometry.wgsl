@group(1) @binding(0) var base_map:texture_2d_array<f32>;
@group(1) @binding(1) var normal_map:texture_2d_array<f32>;
@group(1) @binding(2) var surface_map:texture_2d_array<f32>;
@group(1) @binding(3) var glow_map:texture_2d_array<f32>;
@group(1) @binding(4) var tex_sampler:sampler;
@group(1) @binding(5) var through_map:texture_2d_array<f32>;

struct Input {
    @location(0) p:vec3f,
    @location(1) n:vec3f,
    @location(2) tangent:vec4f,
    @location(3) uv:vec2f,
    @location(4) color:vec4f,
    @location(5) bones:vec4u,
    @location(6) weights:vec4f,
    @builtin(instance_index) instance:u32,
}
struct Raster {
    @invariant @builtin(position) pos:vec4f,
    @location(0) world:vec3f,
    @location(1) normal:vec3f,
    @location(2) tangent:vec4f,
    @location(3) uv:vec2f,
    @location(4) color:vec4f,
    @location(5) @interpolate(flat) index:u32,
    @location(6) last:vec4f,
    @location(7) local:vec3f,
    @location(8) elevation:f32,
}
struct GroundPoint {
    height:f32,
    slope:u32,
    weights:u32,
    tint:u32,
    overlay:f32,
}
@group(0) @binding(6) var<storage, read> land:array<GroundPoint>;
struct GroundVertex {
    world:vec3f,
    normal:vec3f,
    weights:vec4f,
    tint:vec3f,
    masks:vec2f,
    surface:f32,
    macro_height:f32,
    compact:f32,
}

fn ground_uvw(p:vec2f)->vec2f {
    let large=vec2f(noise(p*0.112),noise(p*0.121+77.));
    let mid=vec2f(noise(p*0.73+2.3),noise(p*0.63+4.3));
    return p+large*0.48+mid*0.095;
}
fn layer_weights(p:vec2f,weights:vec4f)->vec4f {
    let a=noise(p*1.42+vec2f(5.,3.))-0.5;
    let b=noise(p*4.71+vec2f(8.,7.))-0.5;
    let c=noise(p*0.41-2.3)-0.5;
    let breakup=vec4f(a-b*0.55,-a+b*0.16,c+b*0.51,b*0.54-c);
    let w=max(vec4f(0.),weights+breakup*weights*(1.-weights)*1.94);
    return w/max(0.0001,dot(w,vec4f(1.)));
}
// Let projecting stones and bark survive a transition while fines fill the
// gaps. Absent layers have no contribution, even with extreme scan heights.
fn strata(weights:vec4f,relief:vec4f,contrast:f32)->vec4f{
    let level=weights+clamp(relief,vec4f(-0.47),vec4f(0.47))*1.52;
    let peak=max(max(level.x,level.y),max(level.z,level.w));
    let h=weights*max(vec4f(0.),level-(peak-mix(1.3,0.145,contrast)));
    let w=mix(weights,h,contrast);
    return w/max(dot(w,vec4f(1.)),0.00001);
}
@group(2) @binding(0) var soil_color:texture_2d_array<f32>;
@group(2) @binding(1) var soil_normal:texture_2d_array<f32>;
@group(2) @binding(2) var soil_maps:texture_2d_array<f32>;
@group(2) @binding(3) var soil_grain:texture_2d_array<f32>;
@group(0) @binding(7) var imprints:texture_2d_array<f32>;
@group(0) @binding(9) var support_planes:texture_2d_array<f32>;
// 1 m per virtual tile, with a three-pixel gutter. The page table packs
// four texture indices into each word and reserves zero for untouched soil.
fn pressure_page(p:vec2f)->vec4f{
    if frame.land.w<2u {return vec4f(0.);}
    let offset=p-frame.eye.xz;
    let d2=dot(offset,offset);
    if d2>=49. {return vec4f(0.);}
    let local=vec2i(floor(p))-bitcast<vec2i>(frame.land.yz);
    if any(local<vec2i(0)) || any(local>=vec2i(16)){return vec4f(0.);}
    let packed=frame.pages[local.y][local.x>>2u];
    let index=(packed>>((u32(local.x)&3u)*8u))&255u;
    if index==0u {return vec4f(0.);}
    let uv=(fract(p)*256.+3.)/262.;
    return vec4f(uv,f32(index-1u),1.-smoothstep(30.,49.,d2));
}
fn load_pressure(page:vec4f)->vec4f{
    if page.w==0. {return vec4f(0.);}
    let stamp=textureSampleLevel(imprints,tex_sampler,page.xy,i32(page.z),0.);
    let decoded=(stamp.xyz*255.-128.)*(vec3f(0.044,3.,3.)/127.);
    return vec4f(decoded,stamp.a)*page.w;
}
fn pressure_at(p:vec2f)->vec4f{
    return load_pressure(pressure_page(p));
}

// Compression affects both the shape of large grains and the unresolved
// detail left in the relief map. The tread and its rim remain independent.
fn compaction(p:vec4f)->f32{
    return max(0.84*smoothstep(0.025,0.58,p.w),smoothstep(0.0007,0.012,-p.x));
}

// Analytic noise derivatives keep highlights stable on centimetre-scale banks.
// The last two octaves use rotated axes, so the breakup does not reveal the grid.
fn soil_gradient(p:vec2f)->vec3f {
    let base=floor(p);
    let f=fract(p);
    let t=f*f*(3.-2.*f);
    let dt=6.*f*(1.-f);
    let a=hash12(base);
    let b=hash12(base+vec2f(1.,0.));
    let c=hash12(base+vec2f(0.,1.));
    let d=hash12(base+vec2f(1.));
    let x=mix(b-a,d-c,t.y);
    let y=mix(c-a,d-b,t.x);
    return vec3f(a+(b-a)*t.x+y*t.y-0.5,vec2f(x,y)*dt);
}
fn soil_form(p:vec2f,w:vec4f,o:Object)->vec3f {
    let gain=dot(w,o.model[3]);
    if gain==0. {return vec3f(0.);}
    let scale=o.model[2].w;
    let rotation=mat2x2f(0.802,0.597,-0.597,0.802);
    let sample_pos=rotation*(p/scale);
    let large=soil_gradient(sample_pos*vec2f(0.61,0.94));
    let small=soil_gradient((p/scale)*1.87+39.);
    let fine=soil_gradient(rotation*sample_pos*3.35-7.);
    let height=large.x+small.x*0.395+fine.x*0.129;
    let slope=transpose(rotation)*(large.yz*vec2f(0.61,0.94))+
        small.yz*0.739+transpose(rotation*rotation)*fine.yz*0.432;
    return vec3f(height,slope/scale)*gain;
}
// A bicubic Hermite patch through the corner heights and their measured
// X/Z tangents. Zero mixed derivatives keep its four edges independently
// reproducible. This avoids lighting a smooth slope over a triangular lip.
fn derivative(p:GroundPoint)->vec2f{
    let s=unpack2x16snorm(p.slope);
    return -s*inverseSqrt(max(0.001,1.-dot(s,s)));
}
fn patch_hermite(f:vec2f,step:f32,a:GroundPoint,b:GroundPoint,c:GroundPoint,d:GroundPoint)->vec3f {
    let t=f*f*(3.-2.*f);
    let dt=6.*f*(1.-f);
    let left=f*(1.-f)*(1.-f);
    let right=f*f*(f-1.);
    let dl=(1.-f)*(1.-3.*f);
    let dr=f*(3.*f-2.);
    let x=vec4f(1.-t.x,t.x,left.x,right.x);
    let z=vec4f(1.-t.y,t.y,left.y,right.y);
    let dx=vec4f(-dt.x,dt.x,dl.x,dr.x);
    let dz=vec4f(-dt.y,dt.y,dl.y,dr.y);
    let ga=step*derivative(a);
    let gb=step*derivative(b);
    let gc=step*derivative(c);
    let gd=step*derivative(d);
    // The local origin avoids amplification of a large world Y in the derivative.
    let u=vec4f(0.,b.height-a.height,ga.x,gb.x);
    let v=vec4f(c.height-a.height,d.height-a.height,gc.x,gd.x);
    let y0=vec2f(ga.y,gb.y);
    let y1=vec2f(gc.y,gd.y);
    let rows=vec4f(dot(x,u),dot(x,v),dot(x.xy,y0),dot(x.xy,y1));
    let gx=vec4f(dot(dx,u),dot(dx,v),dot(dx.xy,y0),dot(dx.xy,y1));
    return vec3f(a.height+dot(rows,z),vec2f(dot(gx,z),dot(rows,dz))/step);
}
fn surface_distance(point:vec2f,lod:vec4f)->f32{
    let d=length(vec3f(point-frame.eye.xz,lod.w));
    let focus=frame.detail_focus;
    if focus.z<=0. {return d;}
    return min(d,lod.z*(focus.w+max(0.,distance(point,focus.xy)-focus.z)*0.41));
}
fn ground_at(cell:vec2f,o:Object,embedded:bool,rooted:bool)->GroundVertex {
    let step=o.model[0].z;
    let size=o.model[0].w;
    let lod=o.model[1];
    let point=(cell-0.5*size)*step;
    let dist=surface_distance(point,lod);
    let ij=min(vec2u(cell),vec2u(u32(size)-1u));
    let stride=u32(size)+1u;
    let id=ij.x+ij.y*stride;
    let f=cell-vec2f(ij);
    // Use the same triangle diagonal as sculpt, ray picks and collision.
    let back=f.x+f.y>1.;
    let a=land[id+select(0u,stride+1u,back)];
    let b=land[id+1u];
    let c=land[id+stride];
    let wc=select(f,1.-f.yx,back);
    let wa=1.-wc.x-wc.y;
    let h=dot(vec3f(a.height,b.height,c.height),vec3f(wa,wc));
    let slope=unpack2x16snorm(a.slope)*wa+unpack2x16snorm(b.slope)*wc.x+unpack2x16snorm(c.slope)*wc.y;
    var n=vec3f(slope.x,sqrt(max(0.,1.-dot(slope,slope))),slope.y);
    let weights=unpack4x8unorm(a.weights)*wa+unpack4x8unorm(b.weights)*wc.x+unpack4x8unorm(c.weights)*wc.y;
    let tint=unpack4x8unorm(a.tint)*wa+unpack4x8unorm(b.tint)*wc.x+unpack4x8unorm(c.tint)*wc.y;
    let mask=dot(vec3f(a.overlay,b.overlay,c.overlay),vec3f(wa,wc));
    var displaced=0.;
    var form=0.;
    // Rooted bark and its attached growth use the same terrain triangle
    // in terrain::surface. Camera-relative smoothing would separate them.
    if !rooted && dist<lod.z {
        let fade=1.-smoothstep(lod.z*0.61,lod.z,dist);
        if !embedded {form=soil_form(point,weights,o).x*fade;}
        if o.emission.x>0. {
            let curved=patch_hermite(f,step,land[id],b,c,land[id+stride+1u]);
            let delta=curved.x-h;
            let limit=min(0.054,step*0.26);
            let weight=fade*o.emission.x*inverseSqrt(1.+sq(delta/limit));
            form+=delta*weight;
            n=safe_unit(mix(n,safe_unit(vec3f(-curved.y,1.,-curved.z)),weight));
        }
    }
    if !embedded && lod.z>0. && dist<lod.z && o.surface.y>0. {
        let center=ground_uvw(point);
        let w=layer_weights(point,weights);
        // Sample only spatial frequencies supported by the local lattice.
        // The filter and displacement fade depend on distance, never on tile.
        let diameter=step*max(1./32.,0.46*dist/lod.z);
        let mips=log2(max(vec4f(1.),diameter*f32(textureDimensions(soil_maps,0).x)/o.detail));
        var relief=vec4f(0.);
        for(var i=0;i<4;i++){
            if w[i]>0.001 {
                let h0=textureSampleLevel(soil_maps,tex_sampler,center/o.detail[i],i,mips[i]).a;
                relief[i]=(h0-o.previous[0][i])*o.previous[1][i];
            }
        }
        let blend=strata(w,relief,o.model[2].x);
        displaced=o.surface.y*dot(blend,relief)*(1.-smoothstep(lod.z*0.57,lod.z,dist));
    }
    var pressed=0.;
    if !embedded && frame.land.w>=2u {
        let natural=displaced+form;
        let page=pressure_page(point);
        let imprint=load_pressure(page);
        let load=compaction(imprint);
        // Crush peaks. Filling a hollow may only consume part of the sink,
        // so a boot never pushes a pre-existing depression up into a lump.
        form+=imprint.x-max(form*load*0.64,min(0.,imprint.x*0.24));
        displaced-=max(displaced*load*0.72,min(0.,imprint.x*0.34));
        pressed=imprint.w;
        if frame.land.w==3u && page.w>0. {
            let plane=textureSampleLevel(support_planes,tex_sampler,page.xy,i32(page.z),0.).xy;
            // The pad shears off peaks but only a few millimetres of displaced
            // fines can fill a hollow. The offset has premultiplied coverage.
            let clamped=min(natural+0.002,(plane.x*255.-128.)*(0.088/127.)/max(plane.y,0.001));
            form+=(clamped-form-displaced)*plane.y*page.w;
        }
    }
    return GroundVertex(vec3f(point.x,h+displaced+form,point.y),n,weights,tint.rgb*2.,vec2f(mask,tint.a),displaced,form,pressed);
}

// The second row of the deformation Jacobian. The X and Z rows are
// identity, so one extra vec3 transforms the full shading basis.
struct Deformed { world:vec3f,dy:vec3f,lean:vec3f,shift:f32 }
fn unchanged(p:vec3f)->Deformed{return Deformed(p,vec3f(0.,1.,0.),vec3f(0.),0.);}
fn warp_axis(v:vec3f,d:Deformed)->vec3f{return vec3f(v.x,dot(v,d.dy),v.z)+d.lean*v.y;}
fn ground_contact(p:vec3f,m:mat4x4f,o:Object)->Deformed{
    let mode=(o.flags.w>>18u)&3u;
    if mode==0u || frame.land.w==0u {return unchanged(p);}
    let surface=objects[frame.land.x];
    let grid=surface.model[0];
    let anchor=m[3].xyz;
    let root=mode==3u && (o.flags.w&512u)!=0u;
    let reach=max(0.5,4.85*length(m[1].xyz));
    let height=p.y-anchor.y;
    if root && height>=reach {return unchanged(p);}
    let cell=clamp(select(p.xz,anchor.xz,mode==1u)/grid.z+grid.w*0.5,vec2f(0.),vec2f(grid.w));
    let g=ground_at(cell,surface,mode==3u,root);
    if mode==1u {
        let flatten=select(0.,max(0.,p.y-anchor.y)*0.78*g.compact,o.detail.z>0.);
        return unchanged(p+vec3f(0.,g.surface+g.macro_height-flatten,0.));
    }
    if root {
        // Seat each foot at the height of its own terrain triangle. A
        // smooth vertical falloff keeps the bole and crown fixed. Bound
        // upward displacement to avoid folding wood on a steep bank.
        let t=clamp(height/reach,0.,1.);
        let gain=1.-smoothstep(0.,1.,t);
        let lift=g.world.y+o.detail.w-anchor.y;
        let rise=min(lift,reach*0.54);
        let slope=-g.normal.xz/max(0.2,g.normal.y);
        let grad=select(slope*gain,vec2f(0.),lift>rise);
        let dy=1.-6.*t*(1.-t)*rise/reach;
        return Deformed(p+vec3f(0.,gain*rise,0.),vec3f(grad.x,dy,grad.y),vec3f(0.),0.);
    }
    let up=safe_unit(m[1].xyz);
    let above=dot(p-anchor,up)*(1.-g.compact*0.63);
    let slope=-g.normal.xz/max(0.13,g.normal.y);
    let dy=up+vec3f(slope.x,0.,slope.y);
    return Deformed(vec3f(p.x,g.world.y+above+o.detail.w,p.z),dy,vec3f(0.),0.);
}
fn landscape_morph(origin:vec2f,step:f32,size:f32,lod:vec4f)->vec2f {
    var cell=origin;
    // A corner can sit two bands farther away than the nearest tile edge.
    // Walk every coarser lattice that corner traverses. A shared position
    // experiences the same collapses regardless of the tile's starting level.
    var span=lod.x;
    var threshold=lod.y;
    for(var i=0;i<5;i++){
        if span>=1. || threshold<=0. {break;}
        let before=(cell-0.5*size)*step;
        let radius=surface_distance(before,lod);
        let morph=smoothstep(0.69*threshold,threshold,radius);
        cell-=vec2f(vec2u(round(cell/span))&vec2u(1u))*(span*morph);
        if radius<threshold {break;}
        span*=2.;
        threshold*=2.;
    }
    return cell;
}
fn landscape_vertex(v:Input,o:Object)->GroundVertex {
    if o.flags.z==0u {
        return GroundVertex(v.p,v.n,v.color,vec3f(v.bones.xyz)/16384.,v.uv,0.,0.,0.);
    }
    let data=o.model[0];
    let lod=o.model[1];
    let cell=landscape_morph(data.xy+v.p.xz*lod.x,data.z,data.w,lod);
    return ground_at(cell,o,false,false);
}
fn transform(v:Input,m:mat4x4f,bone:u32)->mat4x4f {
    var model=m;
    if bone!=0u && dot(v.weights,vec4f(1.))>0.001 {
        let skin=joints[bone+v.bones.x]*v.weights.x+joints[bone+v.bones.y]*v.weights.y+
                 joints[bone+v.bones.z]*v.weights.z+joints[bone+v.bones.w]*v.weights.w;
        model=model*skin;
    }
    return model;
}
// A flexible instance carries displacement of the upper stem in the
// otherwise implicit final row of its two affine transforms.
fn part_plants(hit:Deformed,w:vec3f,anchor:vec3f,lean:vec3f)->Deformed{
    let h=w.y-anchor.y;
    if h<=0.0001||all(lean==vec3f(0.)){return hit;}
    // Integrate a smooth ramp from the root, then ease to a maximum
    // deflection of 42 cm. Transform the shading frame with its derivative.
    let ratio=h/(h+0.052);
    let reach=h*ratio;
    let k=1.+dot(lean,lean)*sq(reach/0.42);
    let scale=inverseSqrt(k);
    let derivative=ratio*(2.-ratio)*scale/k;
    let delta=lean*(reach*scale);
    return Deformed(hit.world+delta,hit.dy,lean*derivative,dot(delta,delta));
}
fn position(p:vec3f,m:mat4x4f,o:Object,t:f32,weight:f32,contact:bool,previous:bool)->Deformed {
    var w=(m*vec4f(p,1.)).xyz;
    if o.flags.y!=1u && o.detail.z>0. {
        let gust=sin(w.x*0.8+t*2.4+w.z*0.31)+0.5*sin(w.z*1.54+t*3.8);
        // Generated limbs share one bend weight with each attached shoot.
        let bend=select(clamp(p.y,0.,1.),-weight-1.,weight<=-1.);
        let strength=frame.weather.x*o.detail.z*gust*bend*0.16;
        w+=vec3f(1.,-0.06,0.55)*strength;
    }
    var hit=unchanged(w);
    if contact && (o.flags.w&786432u)!=0u {hit=ground_contact(w,m,o);}
    let lean=select(vec3f(o.model[0].w,o.model[1].w,o.model[2].w),vec3f(o.previous[0].w,o.previous[1].w,o.previous[2].w),previous);
    return part_plants(hit,w,m[3].xyz,lean);
}
@vertex fn land_vs(v:Input)->Raster {return vertex(v,1u);}
@vertex fn rigid_vs(v:Input)->Raster {return vertex(v,0u);}
@vertex fn geometry_vs(v:Input)->Raster {return vertex(v,2u);}
fn vertex(v:Input,path:u32)->Raster {
    let object_id=visible_indices[v.instance];
    let o=objects[object_id];
    if path==1u {
        let g=landscape_vertex(v,o);
        let tangent=safe_unit(vec3f(1.,0.,0.)-g.normal*g.normal.x);
        let current=vec4f(g.world,1.);
        return Raster(frame.vp*current,g.world,g.normal,vec4f(tangent,-1.),g.masks,g.weights,object_id,frame.prev_vp*current,g.tint,g.surface);
    }
    let model=transform(v,o.model,o.flags.z);
    let point=position(v.p,model,o,frame.eye.w,v.color.w,path==2u,false);
    let p=point.world;
    var last=vec4f(0.,0.,0.,1.);
    if frame.temporal.z>0. && frame.temporal.w>0. {
        // Static, resident scatter only needs camera reprojection.
        var old=p;
        if o.flags.y<2u || o.detail.z>0. || o.flags.z!=0u || flexibility(o.flags.w)>0. || any(o.model[0].xyz!=o.previous[0].xyz) {
            let prev=transform(v,o.previous,select(0u,u32(o.detail.w),o.flags.z!=0u));
            old=position(v.p,prev,o,frame.prev_eye.w,v.color.w,path==2u,true).world;
        }
        last=frame.prev_vp*vec4f(old,1.);
    }
    let a=warp_axis(model[0].xyz,point);
    let b=warp_axis(model[1].xyz,point);
    let c=warp_axis(model[2].xyz,point);
    let normal=safe_unit(mat3x3f(cross(b,c),cross(c,a),cross(a,b))*v.n);
    let t=safe_unit(mat3x3f(a,b,c)*v.tangent.xyz);
    let color=vec4f(v.color.rgb,select(v.color.w,1.,v.color.w<=-1.));
    return Raster(frame.vp*vec4f(p,1.),p,normal,vec4f(t,v.tangent.w),v.uv,color,object_id,last,v.p,point.shift);
}
struct ShadowRaster {
    @builtin(position) pos:vec4f,
    @location(0) uv:vec2f,
    @location(1) alpha:vec2f,
}
@group(3) @binding(5) var<uniform> lamp_face:vec4u;
fn shadow_vertex(v:Input,projection:mat4x4f)->ShadowRaster {
    let object_id=visible_indices[v.instance];
    let o=objects[object_id];
    let p=position(v.p,transform(v,o.model,o.flags.z),o,frame.eye.w,v.color.w,true,false).world;
    return ShadowRaster(projection*vec4f(p,1.),v.uv*o.detail.xy,vec2f(o.surface.w,o.base.a));
}
fn simple_shadow(v:Input,projection:mat4x4f)->ShadowRaster {
    let o=objects[visible_indices[v.instance]];
    let p=position(v.p,transform(v,o.model,o.flags.z),o,frame.eye.w,v.color.w,false,false).world;
    return ShadowRaster(projection*vec4f(p,1.),v.uv*o.detail.xy,vec2f(o.surface.w,o.base.a));
}
// Fully opaque terrain only writes depth. Reuse the exact displacement
// function without invoking cutout sampling or a fragment stage.
fn terrain_depth(v:Input,projection:mat4x4f)->vec4f {
    let o=objects[visible_indices[v.instance]];
    return projection*vec4f(landscape_vertex(v,o).world,1.);
}
@vertex fn terrain_depth0(v:Input)->@builtin(position) vec4f{return terrain_depth(v,frame.cascades[0]);}
@vertex fn terrain_depth1(v:Input)->@builtin(position) vec4f{return terrain_depth(v,frame.cascades[1]);}
@vertex fn terrain_depth2(v:Input)->@builtin(position) vec4f{return terrain_depth(v,frame.cascades[2]);}
@vertex fn depth0(v:Input)->@builtin(position) vec4f{return simple_shadow(v,frame.cascades[0]).pos;}
@vertex fn depth1(v:Input)->@builtin(position) vec4f{return simple_shadow(v,frame.cascades[1]).pos;}
@vertex fn depth2(v:Input)->@builtin(position) vec4f{return simple_shadow(v,frame.cascades[2]).pos;}
@vertex fn leaf0(v:Input)->ShadowRaster {return simple_shadow(v,frame.cascades[0]);}
@vertex fn leaf1(v:Input)->ShadowRaster {return simple_shadow(v,frame.cascades[1]);}
@vertex fn leaf2(v:Input)->ShadowRaster {return simple_shadow(v,frame.cascades[2]);}
@vertex fn sun0(v:Input)->ShadowRaster {return shadow_vertex(v,frame.cascades[0]);}
@vertex fn sun1(v:Input)->ShadowRaster {return shadow_vertex(v,frame.cascades[1]);}
@vertex fn sun2(v:Input)->ShadowRaster {return shadow_vertex(v,frame.cascades[2]);}
@vertex fn lamp_land(v:Input)->@builtin(position) vec4f{return terrain_depth(v,frame.lamps[lamp_face.x]);}
@vertex fn lamp_depth(v:Input)->@builtin(position) vec4f{return simple_shadow(v,frame.lamps[lamp_face.x]).pos;}
@vertex fn lamp_leaf(v:Input)->ShadowRaster {return simple_shadow(v,frame.lamps[lamp_face.x]);}
@vertex fn lamp_detail(v:Input)->ShadowRaster {return shadow_vertex(v,frame.lamps[lamp_face.x]);}
@fragment fn shadow_fs(v:ShadowRaster) {
    let dx=dpdx(v.uv);
    let dy=dpdy(v.uv);
    if v.alpha.x>0. && textureSampleGrad(base_map,tex_sampler,v.uv,0,dx,dy).a*v.alpha.y<v.alpha.x {discard;}
}
struct Surface {
    base:vec4f,
    normal:vec3f,
    arm:vec3f,
    glow:vec3f,
}
fn sampled(uv:vec2f,i:i32)->Surface {
    let dx=dpdx(uv);
    let dy=dpdy(uv);
    return Surface(textureSampleGrad(base_map,tex_sampler,uv,i,dx,dy),
        textureSampleGrad(normal_map,tex_sampler,uv,i,dx,dy).xyz*2.-1.,
        textureSampleGrad(surface_map,tex_sampler,uv,i,dx,dy).xyz,
        textureSampleGrad(glow_map,tex_sampler,uv,i,dx,dy).xyz);
}
// Residual parallax. The mesh has already displaced the surface. Trace
// only the remaining height, with a footprint independent of the ray hit.
struct HeightField {
    pair: vec2i,
    mix1: f32,
    neutral: vec2f,
    amplitude: vec2f,
    freq: vec2f,
    gx: vec2f,
    gy: vec2f,
}
fn local_h(h:HeightField,p:vec2f)->f32 {
    let a=(textureSampleGrad(soil_maps,tex_sampler,p*h.freq.x,h.pair.x,h.gx*h.freq.x,h.gy*h.freq.x).a-h.neutral.x)*h.amplitude.x;
    if h.mix1<0.018 {return a;}
    let b=(textureSampleGrad(soil_maps,tex_sampler,p*h.freq.y,h.pair.y,h.gx*h.freq.y,h.gy*h.freq.y).a-h.neutral.y)*h.amplitude.y;
    return mix(a,b,h.mix1);
}
fn soil_ray(h:HeightField,origin:vec2f,slope:vec2f,center:f32,span:f32)->vec3f{
    let count=select(6,12,frame.counts.y>=2u);
    let dh=span*2./f32(count);
    var level=center+span;
    var previous=1.;
    for(var i=0;i<=count;i++){
        let hit=origin+slope*(level-center);
        let value=level-local_h(h,hit);
        if value<=0. {
            if i==0 {return vec3f(hit,level);}
            let root=level+dh*clamp(-value/max(0.00001,previous-value),0.,1.);
            return vec3f(origin+slope*(root-center),root);
        }
        previous=value;
        level-=dh;
    }
    return vec3f(origin-slope*span,center-span);
}
// Short horizon test inside the sun shadow texel. Use increasing distances
// so contact is resolved at millimetre scale near a lip.
fn soil_shadow(h:HeightField,p:vec2f,base:f32,n:vec3f,span:f32)->f32{
    let light=frame.sun.xyz;
    let rise=dot(n,light)/max(n.y,0.31);
    let step=max(0.0015,span*0.125);
    var block=0.;
    for(var j=1;j<=6;j++){
        let a=f32(j);
        let d=step*a*(0.62+a*0.25);
        let wall=local_h(h,p+light.xz*d)-base-d*rise;
        block=max(block,(wall-step*0.45)/d);
    }
    return smoothstep(0.,0.47,block);
}
// The residual normal captures fine cracks while a short height trace
// gives the silhouette-facing side of a trunk parallax. Lichen follows
// vertical channels and moss accumulates in sheltered folds at the base.
fn volume_noise(p:vec3f)->f32{
    let k=floor(p.z);
    let f=fract(p.z);
    let st=p.xy+vec2f(43.,17.)*k;
    return mix(noise(st),noise(st+vec2f(43.,17.)),f*f*(3.-2.*f));
}

// Coating loss and dirt use rest positions so a moving panel carries its scars.
struct CoatedSurface {
    tint:vec3f, metal:f32, rough:f32, ambient:f32, depth:f32, masks:vec3f,
}
fn scrape(p:vec2f,fw:f32)->f32{
    let tile=floor(p);
    let seed=hash12(tile);
    if seed<0.43 {return 0.;}
    // A single impact may catch the paint twice. The marks share a
    // direction and a bend but taper at different rates.
    let jitter=vec2f(hash12(tile-3.71),hash12(tile+7.9))-0.5;
    let d=fract(p)-0.5-jitter*0.27;
    let angle=vec2f(hash12(tile+24.1)-0.38,0.59*hash12(tile+57.7)-0.295);
    let axis=angle*inverseSqrt(max(1.e-8,dot(angle,angle)));
    let x=dot(d,axis);
    let span=0.115+0.225*hash12(tile-19.8);
    let end=max(0.,1.-sq(x/span));
    let y=dot(d,vec2f(-axis.y,axis.x))+x*x*(seed-0.61)*0.47;
    let w=clamp(fw*0.6,1.e-5,0.07);
    let r=(0.002+0.0043*jitter.x)*end;
    let main=clamp((r+w-abs(y))/(2.*w),0.,1.)+clamp((r+w+abs(y))/(2.*w),0.,1.)-1.;
    let lip=abs(y+0.039+jitter.y*0.046-x*0.04);
    let other=min(0.65,0.57*r/w)*smoothstep(-w,w,0.72*r-lip)*smoothstep(0.61,0.81,seed);
    return clamp(main+other,0.,1.)*(1.-smoothstep(0.036,0.094,fw));
}
fn coat_material(v:Raster,base:vec3f,r:f32,m:f32,ao:f32,width:f32,coeff:vec4f,kind:u32)->CoatedSurface {
    let dx=dpdx(v.world);
    let dy=dpdy(v.world);
    let nx=dpdx(v.normal);
    let ny=dpdy(v.normal);
    // Differential of the geometric normal in the surface tangent plane.
    // Removing the screen-space metric keeps a tilted bevel the same width.
    let first=vec3f(dot(dx,dx),dot(dx,dy),dot(dy,dy));
    let second=vec3f(dot(dx,nx),dot(dx,ny)+dot(dy,nx),dot(dy,ny));
    let det=max(1.e-17,first.x*first.z-first.y*first.y);
    let bend=dot(vec3f(first.z,-first.y,first.x),second)/det;
    let exposed=smoothstep(6.,64.,bend);
    let concave=smoothstep(4.,48.,-bend);
    let cavity=clamp((1.-ao)+max(0.,1.-max(v.color.x,max(v.color.y,v.color.z)))*1.53+concave*0.51,0.,1.);
    let p=v.local;
    let q=vec2f(p.x-p.z*0.573,p.y+p.z*0.79);
    let broad=volume_noise(p*5.71+1.6)-0.5;
    let fleck=volume_noise(p*17.31+3.73)-0.5;
    let silt=volume_noise(p*51.7+1.3)-0.5;
    let clod=(volume_noise(p*147.1)-0.5)*(1.-smoothstep(0.0035,0.013,width));
    let grain=(volume_noise(p*431.7)-0.5)*(1.-smoothstep(0.0012,0.006,width));
    let speck=(volume_noise(p*1211.4)-0.5)*(1.-smoothstep(0.00043,0.002,width));
    let run=noise(q*vec2f(106.,9.5)+1.24*broad)-0.5;
    let grit=0.72*silt+0.96*clod+0.74*grain+0.41*speck;
    let chips=0.56*fleck+0.19*broad+grit;
    let crisp=0.055+min(0.13,width*21.);
    let score=(1.-min(0.76,cavity*0.78))*(0.73*exposed+chips)+coeff.x*0.84-1.10;
    let chip=smoothstep(-crisp,crisp,score)*min(1.,coeff.x*3.);
    let primer=smoothstep(-0.15-crisp,crisp,score)*min(1.,coeff.x*3.);
    let cuts=scrape(q*9.4+vec2f(0.38,0.27),width*9.4)
        +scrape(vec2f(p.y+p.z*0.39,p.x-p.z*0.69)*19.51+0.72,width*19.51)
        +0.66*scrape(vec2f(p.y+p.x*0.48,p.z-p.x*0.32)*25.87+0.9,width*25.87);
    let mark=clamp(cuts*coeff.y*1.64*(0.93+fleck-clod)*max(0.,1.-cavity),0.,1.);
    let cut=max(chip,mark);
    var raw=vec3f(0.29,0.315,0.334);
    var metal=0.88;
    if kind==1u {raw=vec3f(0.56,0.55,0.525);metal=0.92;}
    if kind==2u {raw=vec3f(0.119,0.051,0.023);metal=0.11;}
    if kind==3u {raw=vec3f(0.061,0.054,0.041);metal=0.;}
    let under=mix(vec3f(0.092,0.036,0.013),raw,0.12);
    let bleach=0.21*broad+0.075*run+0.113*fleck+0.113*grit+0.13*speck;
    let imperfections=clamp(coeff.x+coeff.z+coeff.w,0.,1.);
    let intact=base*max(0.4,1.+imperfections*(bleach+0.16*grain+0.13*silt));
    let chipped=mix(mix(intact,under,primer*0.79),raw*(0.89+0.56*grain+0.23*silt),cut);
    let pool=0.23*broad+0.51*fleck+0.3*run+0.57*grit;
    let g=0.66*cavity+0.17*concave+pool+coeff.z*0.84-0.81;
    let crust=smoothstep(-0.08-crisp,0.18+crisp,g)*min(1.,coeff.z*3.6);
    let top=clamp(v.normal.y*0.74+0.21,0.,1.);
    let film=coeff.w*clamp(0.14+0.43*cavity+0.22*run+0.46*silt+0.35*fleck+0.18*grit+top*0.52,0.,1.);
    let clay=vec3f(0.071,0.033,0.015)*max(0.18,0.92+0.85*silt+0.9*grain+0.81*clod);
    let soil=mix(chipped,clay,crust);
    let patina=mix(soil*(1.-0.34*film),vec3f(0.216,0.125,0.053),0.49*film);
    var rough=clamp(r+(0.06+0.126*fleck+0.17*grit+0.09*run)*imperfections,0.06,1.);
    rough=mix(rough,0.341+0.23*grain,cut);
    rough=mix(rough,0.718+0.16*grain+0.15*silt,crust);
    rough=mix(rough,0.866,film);
    let height=0.00117*crust*(1.+0.56*grain+0.29*clod)-0.00045*chip-0.00023*mark
        +imperfections*(0.000077*grain+0.000062*speck);
    return CoatedSurface(patina,mix(m,metal,cut)*(1.-crust)*(1.-film),rough,
         ao*(1.-crust*0.18-0.12*concave*imperfections),height,vec3f(cut,crust,film));
}

fn bark(v:Raster,uv:vec2f,moss_amount:f32,relief:bool)->Surface {
    let n=safe_unit(v.normal);
    let t=safe_unit(v.tangent.xyz-n*dot(n,v.tangent.xyz));
    let b=cross(n,t)*v.tangent.w;
    let eye=frame.eye.xyz-v.world;
    let fade=1.-smoothstep(5.5,27.,length(eye));
    let dx=dpdx(uv);
    let dy=dpdy(uv);
    // Two independent scans. Keep the coarse bark colour and fine fibres
    // underneath a strip of deeper relief shared with the stem generator.
    let ratio=vec2f(1.,0.67);
    let detail=v.uv*ratio;
    let gx=dpdx(detail);
    let gy=dpdy(detail);
    let toe=1.-smoothstep(5.3,13.,v.local.y);
    let weight=select(0.,fade*(0.69+0.31*toe),relief);
    var neutral=0.5;
    if weight>0. {
        // Recenter each trace on the low-pass, displaced stem surface.
        let level=log2(max(1.,f32(textureDimensions(glow_map,0).x)/42.));
        neutral=textureSampleLevel(glow_map,tex_sampler,detail,0,level).w;
    }
    var st=uv;
    if fade>0.01 && frame.counts.y>0u {
        let ray=vec2f(dot(eye,t),dot(eye,b))/max(0.27*length(eye),dot(n,eye));
        let reach=mix(vec2f(0.019),vec2f(0.027,0.023),weight)*fade*ray;
        var last=0.81;
        var diff=1.;
        for(var i=0;i<=10;i++){
            let a=0.81-f32(i)*0.063;
            let step_uv=reach*(a-0.5);
            var height=0.5;
            if relief {
                let z=textureSampleGrad(glow_map,tex_sampler,detail+step_uv*ratio,0,gx,gy).w;
                height=0.5+(z-neutral)*1.73;
            }else{
                height=textureSampleGrad(surface_map,tex_sampler,uv+step_uv,0,dx,dy).a;
            }
            let d=a-height;
            if d<=0. || i==10 {
                st=uv+reach*(mix(last,a,clamp(diff/max(diff-d,0.0001),0.,1.))-0.5);
                break;
            }
            diff=d;
            last=a;
        }
    }
    let props=textureSampleGrad(surface_map,tex_sampler,st,0,dx,dy);
    let scan_uv=detail+(st-uv)*ratio;
    var ridge=vec4f(0.5,0.5,0.5,neutral);
    if weight>0. {
        ridge=textureSampleGrad(glow_map,tex_sampler,scan_uv,0,gx,gy);
    }
    let trench=weight*smoothstep(0.013,0.14,neutral-ridge.a);
    let p=v.local;
    // The orientation of the surface varies through an entire revolution.
    // Sample in 3D to avoid a collapsed projection along tangent directions.
    let shift=p+vec3f(p.y*0.049,-0.16*p.z,0.064*p.x);
    let coarse=volume_noise(shift*vec3f(1.37,0.71,1.27));
    let bark_ridge=noise(uv*vec2f(33.,4.)+coarse*0.81);
    let grain=volume_noise(shift*48.+0.5*coarse);
    let freckle=volume_noise(shift*12.+grain*0.7);
    let lichen=fade*smoothstep(0.69,0.83,coarse*0.25+freckle*0.42+grain*0.29+0.067*bark_ridge)*moss_amount;
    let damp=1.-smoothstep(-0.23,2.76,p.y-coarse*1.17);
    let bed=coarse*0.45+freckle*0.31+grain*0.24+0.15*n.y+0.17*(0.5-props.a);
    let moss=damp*smoothstep(0.486,0.659,bed+0.09*trench)*moss_amount;
    let base=textureSampleGrad(base_map,tex_sampler,st,0,dx,dy);
    let grain_tint=0.61+0.32*coarse+0.31*bark_ridge;
    let grooves=0.69+0.51*props.a+0.1*props.r;
    let deposit=mix(vec3f(0.011,0.017,0.003),vec3f(0.072,0.117,0.019),grain*grain)*grooves;
    var color=mix(base.rgb*grain_tint*grooves,deposit,moss*0.93);
    color=mix(color,vec3f(0.177,0.206,0.126)*grooves,lichen*0.52);
    var tn=textureSampleGrad(normal_map,tex_sampler,st,0,dx,dy).xyz*2.-1.;
    // Finer, independently scaled bark fibers keep local relief where the
    // fluted base stretches the scan. Filter them out before they alias.
    if relief {
        // OpenGL scan Y points up. Our stem V runs down from the crown.
        tn.y=-tn.y;
        if weight>0. {
            let split=(ridge.xy*2.-1.)*vec2f(0.82,-0.54);
            let tint=clamp(1.+(ridge.b-0.5)*2.19,0.31,1.56);
            let cedar=mix(vec3f(0.99,0.883,0.842),vec3f(0.69,0.68,0.61),damp*0.68);
            color*=mix(vec3f(1.),cedar*tint,weight*(1.-0.36*moss))*(1.-0.55*trench);
            tn=safe_unit(tn+vec3f(split*weight,0.));
        }
    }
    let scale=vec2f(4.,3.7);
    let fine=fade*(1.-smoothstep(0.004,0.019,max(length(dx),length(dy))));
    if fine>0. {
        let fb=st*scale+vec2f(0.374,0.794);
        let fibers=(textureSampleGrad(normal_map,tex_sampler,fb,0,dx*scale,dy*scale).xyz*2.-1.)*vec3f(1.,select(1.,-1.,relief),1.);
        // Fine secondary checks are short and broken. Keep a whole
        // number of repeats around the circumference, even on branch stubs.
        if weight>0. {
            let scale2=vec2f(3.,2.49);
            let check=textureSampleGrad(glow_map,tex_sampler,scan_uv*scale2+vec2f(0.87,0.583),0,gx*scale2,gy*scale2);
            let amount=(0.16+0.35*freckle)*weight*fine;
            tn+=vec3f((check.xy*2.-1.)*vec2f(1.,-0.61)*amount,0.);
            color*=max(0.42,1.+(check.b-0.5)*amount*2.03);
        }
        let fur=soil_gradient(st*vec2f(117.,9.)+bark_ridge*1.42);
        let dotting=soil_gradient(st*vec2f(184.,226.)+grain*0.35);
        let tuft=mix(vec2f(-fur.y,fur.z*0.22)*0.202,-dotting.yz*0.293,moss);
        // High-pass detail restores the scan's fibers without applying average
        // bark color or baked shadows twice. Keep the footprint anisotropic.
        let fibers_rgb=textureSampleGrad(base_map,tex_sampler,fb,0,dx*scale,dy*scale).rgb;
        let fiber_mean=textureSampleGrad(base_map,tex_sampler,fb,0,dx*scale*9.,dy*scale*9.).rgb;
        let detail=clamp((luma(fibers_rgb)+0.009)/(luma(fiber_mean)+0.009),0.31,2.4);
        let veneer=(1.-smoothstep(0.00055,0.0028,max(length(dx),length(dy))))*(1.-moss*0.65);
        tn=safe_unit(tn+vec3f(fibers.xy*(0.63+0.31*veneer)+tuft,0.)*fine);
        color*=mix(1.,detail,0.61*veneer)*(1.+(fur.x*0.25+dotting.x*0.37)*fine);
    }
    return Surface(vec4f(color,base.a),tn,vec3f(props.r*(1.-0.43*trench),mix(max(props.g,weight*0.79),0.95,moss),props.b),vec3f(0.));
}
// Project steep banks in metres along the two vertical planes. A slope
// in texture space becomes a world-space surface gradient before blending,
// so rotating a bank never rotates highlights into the terrain.
// A separate detail scan packs tangent XY, relative brightness and roughness.
// Express the rotated detail in the same OpenGL frame as the painted layer,
// then rotate it onto that normal. This retains the broader slope under grit.
fn grain_octave(s:Surface,p:vec2f,gx:vec2f,gy:vec2f,freq:f32,rotation:mat2x2f,k:f32)->Surface {
    if k<=0.001 { return s; }
    let q=rotation*freq;
    let fine=textureSampleGrad(soil_grain,tex_sampler,q*p,0,q*gx,q*gy);
    // OpenGL tangent Y points toward decreasing texture V. Transforming
    // into and back from that frame changes the inverse rotation to R.
    let slope=rotation*((fine.xy*255.-128.)/127.)*k;
    let t=safe_unit(s.normal)+vec3f(0.,0.,1.);
    let u=vec3f(-slope,1.);
    let r=safe_unit(t*dot(t,u)-u*t.z);
    var out=s;
    out.normal=r*min(length(s.normal),1.);
    let tone=(fine.b*255.-128.)/83.;
    out.base*=vec4f(vec3f(clamp(1.+k*tone,0.32,2.23)),1.);
    out.arm.r*=1.+k*min(0.,tone)*0.23;
    out.arm.g=mix(s.arm.g,fine.a,0.48*k);
    return out;
}
fn micro_surface(s:Surface,p:vec2f,gx:vec2f,gy:vec2f,freq:f32,k:f32)->Surface {
    if k<=0.001 || freq<=0. {return s;}
    let footprint=max(length(gx),length(gy));
    var result=s;
    let base_rotation=mat2x2f(0.8566,0.51598,-0.51598,0.8566);
    result=grain_octave(result,p,gx,gy,freq,base_rotation,k);
    // When the camera resolves individual grains the scan supplies a
    // second frequency band. Keep the same per-layer mask. Fading on
    // the shorter derivative retains detail in oblique trail views,
    // with a bound on the anisotropy the sampler must accommodate.
    let pixel=max(min(length(gx),length(gy)),0.28*footprint);
    // Restore contrast in the submillimetre band without adding grain
    // to a disabled layer, or sharpening the distant base texture.
    let tooth=min(1.18,sqrt(k)*1.06)*(1.-smoothstep(0.00018,0.0016,pixel));
    if tooth>0.002 {
        let rotation=mat2x2f(-0.718,-0.696,0.696,-0.718);
        result=grain_octave(result,p+0.517/freq,gx,gy,freq*4.83,rotation,tooth);
    }
    return result;
}
fn bank_sample(uv:vec2f,layer:i32,dx:vec2f,dy:vec2f)->Surface{
    let normal=textureSampleGrad(soil_normal,tex_sampler,uv,layer,dx,dy).xyz*2.-1.;
    return Surface(textureSampleGrad(soil_color,tex_sampler,uv,layer,dx,dy),normal,
        textureSampleGrad(soil_maps,tex_sampler,uv,layer,dx,dy).xyz,vec3f(0.));
}
fn bank_mask(v:Raster,o:Object)->f32 {
    if o.emission.y==0. {return 0.;}
    let up=clamp(v.normal.y,0.,1.);
    let band=o.emission.z;
    let ledge=noise(v.world.xz*4.3+v.world.y*2.1)-0.5;
    return o.emission.y*(1.-smoothstep(band-0.139,min(0.999,band+0.105),up+ledge*0.142));
}
fn exposed_bank(v:Raster,o:Object,under:Surface,n:vec3f,slot:i32,blend:f32)->Surface {
    let unit=o.detail[slot]*o.surface.w;
    let p=vec3f(v.world.x,-v.world.y,v.world.z)/unit;
    let dx=dpdx(p);
    let dy=dpdy(p);
    let dir=abs(v.normal.xz);
    let freq=o.surface.z;
    let grain=select(0.,o.model[2].y*unpack4x8unorm(o.flags.w)[slot],freq>0.)*
        (1.-smoothstep(0.002,0.013,max(length(dx),length(dy))*unit));
    let axis=smoothstep(-0.46,0.46,dir.x-dir.y);
    var albedo=vec3f(0.);
    var props=vec3f(0.);
    var gradient=vec3f(0.);
    if axis>0. {
        let a=micro_surface(bank_sample(p.zy+vec2f(0.41,-0.16),slot,dx.zy,dy.zy),p.zy,dx.zy,dy.zy,freq*unit,grain);
        albedo+=axis*a.base.rgb;
        props+=axis*a.arm;
        gradient+=vec3f(0.,a.normal.y,a.normal.x)*axis/max(0.29,a.normal.z);
    }
    if axis<1. {
        let b=micro_surface(bank_sample(p.xy+vec2f(0.83,0.13),slot,dx.xy,dy.xy),p.xy,dx.xy,dy.xy,freq*unit,grain);
        albedo+=(1.-axis)*b.base.rgb;
        props+=(1.-axis)*b.arm;
        gradient+=vec3f(b.normal.xy,0.)*(1.-axis)/max(0.29,b.normal.z);
    }
    let t0=vec3f(1.,0.,0.)-v.normal*v.normal.x;
    let tangent=safe_unit(t0-n*dot(n,t0));
    let north=cross(tangent,n);
    let planar=vec2f(dot(gradient,tangent),dot(gradient,north))*o.previous[2][slot];
    var result=under;
    result.normal=mix(under.normal,safe_unit(vec3f(planar,1.)),blend);
    result.base=vec4f(mix(under.base.rgb,albedo*o.previous[3][slot],blend),under.base.a);
    result.arm=mix(under.arm,props,blend);
    result.glow.x*=1.-blend;
    return result;
}
// During ordinary shading the artist-mask interpolator carries a signed
// change in the bed, normalized to +/- 5 cm. Ignore overlay data and the
// sub-texel error of interpolation on unchanged ground.
fn sediment(code:f32)->f32 {
    let k=code+1.;
    return select(0.,k,code<0. && abs(k)>0.001);
}
fn terrain(v:Raster,o:Object,form:vec3f,load:f32,bed_height:ptr<function,f32>)->Surface {
    let p=v.world.xz;
    let src=ground_uvw(p);
    let gx=dpdx(src);
    let gy=dpdy(src);
    let weights=layer_weights(p,v.color);
    let scales=o.detail;
    let relief=o.surface.y*(1.-0.72*load);
    let settings=o.model[2];
    let neutral=o.previous[0];
    let height_scale=o.previous[1];
    let strength=o.previous[2];
    let reflectance=o.previous[3];
    let view=frame.eye.xyz-v.world;
    let d=length(view);
    let eye=view/d;
    let n=safe_unit(v.normal-vec3f(form.y,0.,form.z)*v.normal.y);
    let near=1.-smoothstep(5.,21.,d);
    let bank=bank_mask(v,o)*(1.-load);
    var first=0;
    var second=1;
    if weights[1]>weights[0] {first=1;second=0;}
    for(var i=2;i<4;i++){
        if weights[i]>weights[first] {second=first;first=i;}
        else if weights[i]>weights[second] {second=i;}
    }
    var shadow=0.;
    var origin=src;
    if bank<0.999 && near>0. && relief>0. && frame.counts.y!=0u && frame.counts.w==0u {
        let mix1=weights[second]/max(0.001,weights[first]+weights[second]);
        let h=HeightField(vec2i(first,second),mix1,vec2f(neutral[first],neutral[second]),
            vec2f(height_scale[first],height_scale[second])*relief,1./vec2f(scales[first],scales[second]),gx,gy);
        let span=clamp(mix(h.amplitude.x,h.amplitude.y,mix1)*select(0.48,0.215,o.flags.z!=0u),0.00001,0.038);
        let slope=eye.xz*n.y/max(0.22,dot(n,eye));
        let fade=near*smoothstep(0.035,0.28,dot(n,eye));
        let hit=soil_ray(h,src,slope*fade,v.elevation,span);
        origin=hit.xy;
        if settings.z>0. && frame.counts.y>=2u {
            let contact=local_h(h,origin);
            shadow=soil_shadow(h,origin,contact,n,span)*near*settings.z;
        }
    }
    var heights=vec4f(0.);
    var channels:array<vec3f,4>;
    for(var i=0;i<4;i++){
        if weights[i]>0.0001 {
            let arm=textureSampleGrad(soil_maps,tex_sampler,origin/scales[i],i,gx/scales[i],gy/scales[i]);
            heights[i]=(arm.w-neutral[i])*height_scale[i];
            channels[i]=arm.rgb;
        }
    }
    let blend=strata(weights,heights,settings.x);
    *bed_height=dot(heights,blend);
    var result=Surface(vec4f(0.),vec3f(0.),vec3f(0.),vec3f(-shadow,0.,0.));
    for(var i=0;i<4;i++){
        let uv=origin/scales[i];
        let dx=gx/scales[i];
        let dy=gy/scales[i];
        if blend[i]>0.0001 {
            let base=textureSampleGrad(soil_color,tex_sampler,uv,i,dx,dy);
            let normal=textureSampleGrad(soil_normal,tex_sampler,uv,i,dx,dy).xyz*2.-1.;
            let weight=blend[i];
            result.base+=base*weight*vec4f(vec3f(reflectance[i]),1.);
            result.normal+=vec3f(normal.xy*strength[i],max(0.08,normal.z))*weight;
            result.arm+=channels[i]*weight;
        }
    }
    let footprint=max(length(gx),length(gy));
    let fine=settings.y*(1.-smoothstep(0.002,0.013,footprint))*(1.-load*0.31);
    let freq=o.surface.z;
    if freq>0. {
        result=micro_surface(result,origin,gx,gy,freq,fine*dot(blend,unpack4x8unorm(o.flags.w)));
    }
    // A +V step walks toward +Z. OpenGL normal maps use +Y toward
    // the top of the source image, in the direction of decreasing V.
    result.normal.y=-result.normal.y;
    if freq==0. && fine>0.001 {
        let s=5.69/scales[first];
        let uv=vec2f(-origin.y,origin.x)*s;
        let dx=vec2f(-gx.y,gx.x)*s;
        let dy=vec2f(-gy.y,gy.x)*s;
        let tooth=textureSampleGrad(soil_normal,tex_sampler,uv,first,dx,dy).xy*2.-1.;
        let grain=textureSampleGrad(soil_maps,tex_sampler,uv,first,dx,dy);
        result.normal+=vec3f(-tooth.y,-tooth.x,0.)*fine;
        let ripple=clamp(grain.a-neutral[first],-0.33,0.33);
        result.base*=vec4f(vec3f(1.+fine*ripple*1.46),1.);
        result.arm.g=clamp(result.arm.g+fine*(0.48*ripple-0.044),0.,1.);
    }
    let side=select(first,i32(o.base.a)-1,o.base.a>0.);
    if bank>0.001 {result=exposed_bank(v,o,result,n,side,bank);}
    if frame.modes.x==17u {
        var layers=blend*(1.-bank);
        layers[side]+=bank;
        result.glow=layers.xyz;
    }
    let macro_tint=0.65+noise(p*0.166)*0.38+0.25*noise(p*0.77);
    let stain=noise(p*5.49+0.45*noise(p*24.))-0.5;
    let buildup=clamp(1.+form.x*7.+stain*settings.y*0.71,0.53,1.49);
    result.base*=vec4f(v.local*macro_tint*buildup,1.);
    let change=sediment(v.uv.x);
    if change!=0. {
        // Silt settles preferentially between grains. Keep the high points
        // of the scanned relief visible through a shallow coat.
        let peaks=dot(heights,blend);
        let fill=smoothstep(0.,0.68,change)*clamp(0.72-1.68*peaks-stain*0.43,0.,1.);
        let scour=smoothstep(0.,0.55,-change);
        result.normal=vec3f(result.normal.xy*(1.-0.55*fill+0.12*scour),result.normal.z);
        let deposit=vec3f(1.14,1.025,0.82)*luma(result.base.rgb);
        result.base=vec4f(mix(result.base.rgb,deposit,0.42*fill)*(1.+0.24*fill-0.065*scour),result.base.a);
        result.arm.g=mix(result.arm.g,0.81,0.58*fill);
        result.arm.r=mix(result.arm.r,1.,0.42*fill);
    }
    return result;
}
// Organic fibers, stone mineral grain and leaf veins are evaluated only
// on generated litter. World-space speckling prevents identical repeats.
// Differentiate the local relief against the visible surface. Projecting
// that gradient into the actual tangent frame avoids a seam at the cut rim.
fn relief_slope(v:Raster,h:f32)->vec2f{
    let dx=dpdx(v.world);
    let dy=dpdy(v.world);
    let n=safe_unit(v.normal);
    let t=safe_unit(v.tangent.xyz-n*dot(v.tangent.xyz,n));
    let b=cross(n,t)*v.tangent.w;
    let along=cross(dy,n);
    let across=cross(n,dx);
    let area=dot(dx,along);
    let grad=(along*dpdx(h)+across*dpdy(h))*(-sign(area)/max(abs(area),1.e-13));
    return clamp(vec2f(dot(t,grad),dot(b,grad)),vec2f(-1.),vec2f(1.));
}
fn litter_material(v:Raster,layer:u32,s:Surface)->Surface{
    var m=s;
    let size=max(length(dpdx(v.world)),length(dpdy(v.world)));
    let p=vec2f(v.world.x+0.281*v.world.y,v.world.z-0.723*v.world.y);
    let far=1.-smoothstep(0.003,0.018,size);
    let grain=(noise(p*651.)-0.5)*(1.-smoothstep(0.0008,0.005,size));
    let chips=(noise(p*167.)-0.5)*far;
    let vein=(noise(v.uv*vec2f(13.,57.)+noise(p*59.)*0.61)-0.5)*far;
    let pores=noise(p*48.+noise(p*137.)*0.4)-0.5;
    var cavity=1.;
    var reflectance=s.base.rgb;
    var normal=vec2f(grain,chips);
    if layer==3u {
        // Sample through the mineral volume on the cap and side walls.
        // Several scales of inclusions share a tilted bedding plane.
        let p3=mat3x3f(0.,0.8,0.6,-0.8,0.36,-0.48,-0.6,-0.48,0.64)*v.local;
        let dx=max(length(dpdx(p3)),length(dpdy(p3)));
        let clear=1.-smoothstep(0.0005,0.0024,dx);
        let fine=1.-smoothstep(0.00009,0.00062,dx);
        let dust=1.-smoothstep(0.000035,0.00017,dx);
        let mass=volume_noise(p3*119.)-0.5;
        let flakes=(volume_noise(v.local*612.+0.41*mass)-0.5)*clear;
        let bond=(volume_noise(p3*1663.+0.62*flakes)-0.5)*fine;
        let grain3=(volume_noise(v.local*4317.)-0.5)*fine;
        let grit=(volume_noise(p3*10220.)-0.5)*dust;
        let stratum=v.uv.y+0.17*mass+0.042*flakes+0.016*bond;
        let seam=abs(fract(stratum*3.75)-0.5);
        let vein=(1.-smoothstep(0.027,0.116,seam))*clear;
        let cleft=smoothstep(0.173,0.42,0.84*flakes+bond*0.53+0.41*mass)*clear;
        let mica=smoothstep(0.31,0.60,bond+0.94*grain3+0.39*grit+0.4*flakes)*fine;
        let pits=smoothstep(0.231,0.475,grain3+0.76*grit-0.48*bond-0.47*mass);
        let rise=smoothstep(-0.0042,0.0027,v.local.y+0.003*(flakes+0.42*bond));
        let film=(1.-rise)*(0.66-0.51*mass);
        reflectance=mix(reflectance,vec3f(0.081,0.036,0.017),film);
        reflectance=mix(reflectance,vec3f(0.255,0.224,0.168),(0.32*vein+mica*0.63)*rise);
        let variation=0.94+0.63*mass+0.59*flakes+0.63*bond+1.19*grain3+0.86*grit-0.33*cleft;
        reflectance*=max(0.126,variation-0.46*pits);
        // Relief amplitudes in metres. Cavity occlusion and roughness
        // follow the same fractures and embedded grains as the height.
        let height=0.000131*(0.73*flakes-0.619*cleft+0.56*bond+0.43*vein
                               +0.327*grain3-0.225*pits+0.131*grit+0.214*mica);
        normal=relief_slope(v,height)*1.46;
        cavity=mix(0.43,1.,rise)*(1.-0.42*pits);
        m.arm.g*=clamp(0.885+0.19*film+0.17*cleft-0.194*vein-0.46*mica+0.23*grain3,0.35,1.13);
    }else if layer==1u {
        // A sunken channel bordered by two waxy ribs, with a papery
        // sheath where paired needles separate. Fade before the width
        // of the groove falls below one pixel.
        let across=v.uv.x*2.-1.;
        let y=v.uv.y;
        let px=max(0.001,fwidth(across));
        let close=1.-smoothstep(0.28,1.34,px);
        let channel=(1.-smoothstep(0.027,0.151+0.12*px,abs(across)))*close;
        let ridge=(1.-smoothstep(0.091,0.452,abs(abs(across)-0.393)))*close;
        let lines=soil_gradient(v.uv*vec2f(7.4,17.1)+pores*0.18);
        let fiber=lines.x*(1.-smoothstep(0.076,0.49,px));
        let end=smoothstep(0.78,0.976,y);
        let sleeve=(1.-smoothstep(0.011,0.125+0.025*chips,y))*far;
        let rust=smoothstep(0.13,0.48,chips*0.61+pores+grain*0.49);
        let mottling=max(0.123,1.+0.49*grain+0.6*fiber+0.51*chips-0.39*rust);
        reflectance=mix(reflectance,vec3f(0.292,0.159,0.059),0.42*sleeve);
        reflectance*=mottling*(0.931+0.24*ridge-0.4*channel+0.22*end);
        reflectance*=mix(vec3f(1.),vec3f(0.78,0.594,0.399),rust);
        normal=vec2f(0.57*grain+0.29*lines.y*close-0.27*channel*sign(across),0.37*grain+0.41*chips);
        m.arm.g*=0.88+0.15*rust-0.154*ridge;
        cavity=mix(0.56,1.,smoothstep(-0.00021,0.0021,v.local.y))*(1.-0.32*channel);
    }else if layer==4u {
        let uv=v.uv;
        // The central rib tapers toward the tip. Secondary veins follow
        // that rib to the teeth and fork again near the edge. Limit each
        // feature by its projected footprint before it can shimmer.
        let sx=(uv.x-0.5)*2.;
        let x=abs(sx);
        let edge=smoothstep(0.73,1.,x);
        let span=max(fwidth(sx),0.0001);
        let limit=(1.-smoothstep(0.05,0.24,span))*far;
        let width=0.009+0.022*(1.-uv.y);
        let stem=(1.-smoothstep(width*0.44,width+span*0.54,x))*limit;
        let turn=(0.224-0.125*uv.y-0.11*x)*x;
        let axis=(uv.y-turn)*9.5+pores*0.047+0.062*sx+0.086*noise(vec2f(uv.y*4.,3.1))+0.066*chips;
        let ridge=fract(axis+0.5)-0.5;
        let step=max(0.012,0.51*fwidth(axis));
        let side=(1.-smoothstep(0.012,0.048+step,abs(ridge)))*(1.-0.52*x)*limit
                *(1.-smoothstep(0.13,0.55,step));
        let split=abs(fract((x+0.17*abs(ridge)+0.020*pores+0.014*chips)*10.1)-0.5);
        let tiny=(1.-smoothstep(0.008,0.137,split))*(1.-smoothstep(0.017,0.069,span))
                 *smoothstep(0.05,0.26,x)*(1.-abs(ridge));
        let rib=max(stem,side*0.78)+tiny*0.36;
        let curl=0.5+0.5*cos(6.283185*axis);
        let rust=chips+pores*0.67+0.42*grain+0.097*edge;
        let fleck=smoothstep(0.19,0.47,rust);
        let yellow=vec3f(1.16,1.34,1.7);
        reflectance=mix(reflectance*vec3f(0.97,0.95,0.91),reflectance*yellow,0.39+0.41*pores);
        reflectance*=max(0.14,0.82+grain*0.84+pores*0.79+0.138*(curl-0.5)*limit
                         +0.33*stem+0.405*rib-0.612*fleck-0.25*edge);
        reflectance+=vec3f(0.028,0.017,0.007)*rib;
        let across=sign(sx)*(0.34*stem+0.13*edge*chips-0.11*side*sign(ridge));
        let along=side*sign(ridge)*0.43+0.14*limit*sin(axis*6.283185);
        normal=vec2f(across+grain*0.51+0.23*chips,along+chips*0.37+0.21*grain);
        m.arm.g*=0.94+0.11*fleck-0.18*stem;
        cavity=mix(0.56,1.,smoothstep(-0.001,0.011,v.local.y));
    }else if layer==8u {
        let stem=1.-smoothstep(0.012,0.115,abs(v.uv.x-0.5));
        let buds=(volume_noise(v.world*773.)-0.5)*(1.-smoothstep(0.0006,0.003,size));
        let fleck=volume_noise(v.world*199.)-0.5;
        cavity=mix(0.28,1.,smoothstep(-0.002,0.012,v.local.y));
        reflectance*=max(0.12,0.82+buds*0.95+fleck*0.64+pores*0.35+stem*far*0.45);
        normal=vec2f(buds+fleck*0.41,chips-buds*0.47);
        m.arm.g=0.91;
    }else if layer==9u {
        // Bands grow across the leathery upper cap. The pore layer on
        // the underside is matte, with a fine stipple and no growth rings.
        let cap=smoothstep(-0.91,0.,v.uv.x);
        let growth=v.uv.y+pores*0.037+chips*0.021;
        let bands=sin(growth*52.)*0.19+sin(growth*169.)*0.123;
        let porescale=1.-smoothstep(0.00024,0.0017,size);
        let pore=porescale*(volume_noise(v.local*1230.)-0.5);
        let stripe=bands*far*cap;
        cavity=mix(0.29,1.,smoothstep(-0.006,0.031,v.local.y));
        reflectance*=1.+stripe+chips*0.49+grain*0.4+0.66*pore;
        normal=vec2f(chips*0.32+pore*0.69,stripe+grain*0.43);
        m.arm.g=mix(0.945,0.66,cap);
    }else if layer==2u {
        // Weathered bark peels lengthwise. The fractured end grain has
        // separate radial coordinates encoded below the bark UV range.
        let end=v.uv.y<0.;
        let bark=soil_gradient(v.uv*vec2f(47.,27.)+0.49*pores);
        let cut=smoothstep(0.046,0.171,abs(v.uv.y+1.));
        let fiber=clamp(0.95+chips*0.794+0.65*grain+0.79*pores+0.63*bark.x*far,0.21,1.78);
        let growth=0.23*cos(131.*v.uv.y+1.6*pores)*far;
        let core=vec3f(0.289,0.143,0.057)*(0.93-0.56*cut+growth);
        reflectance=mix(reflectance,core,select(0.,0.79,end))*fiber;
        normal=vec2f(grain,chips)*0.76+bark.yz*far*vec2f(0.067,0.32);
        cavity=mix(0.28,1.,smoothstep(-0.004,0.007,v.local.y));
        m.arm.g*=0.93+0.14*chips;
    }else if layer==6u || layer==7u {
        // Live roots have long undulating cracks across a rough protective
        // outer layer. Traffic exposes a smoother, lighter wood on the crown.
        let warp=soil_gradient(v.uv*vec2f(27.,9.)+4.);
        let crooked=v.uv+vec2f(warp.x*0.008,pores*0.001);
        let split=soil_gradient(crooked*vec2f(179.,19.));
        let fiber=soil_gradient(crooked*vec2f(563.,63.)+3.45);
        let cut=smoothstep(0.16,0.45,-split.x+0.37*fiber.x)*far;
        let above=smoothstep(-0.012,0.022,v.local.y);
        let worn=smoothstep(0.53,0.91,v.normal.y+0.62*warp.x+0.38*pores)*above;
        let surface_noise=0.85+pores*0.68+chips*0.72+grain*0.64;
        let bark=surface_noise*max(0.11,1.+far*(0.76*split.x+0.84*fiber.x)-0.67*cut);
        let dry=reflectance*vec3f(1.37,1.32,1.28)+vec3f(0.009,0.006,0.003);
        reflectance=mix(reflectance*bark,dry*bark,worn*0.66);
        cavity=mix(0.38,1.,above)*(1.-0.37*cut);
        normal=vec2f(-split.y-0.6*fiber.y,split.z*0.14+fiber.z*0.24)*far*0.71+vec2f(chips,grain)*0.84;
        m.arm.g*=1.08-worn*0.17+chips*0.094;
        if layer==7u{
            let k=soil_gradient(v.uv*vec2f(49.,17.)+vec2f(0.18*warp.x,0.72*pores));
            let moss=smoothstep(0.24,0.61,pores*0.66+k.x*0.59+chips*0.39+grain*0.4+0.16*warp.x);
            let packed_soil=1.-smoothstep(0.007,0.043,v.local.y+0.022*pores+0.009*chips);
            let earth=vec3f(0.061,0.027,0.014)*surface_noise*max(0.12,1.+1.04*chips+0.71*pores+grain);
            reflectance=mix(reflectance,earth,0.55*packed_soil);
            reflectance=mix(reflectance,vec3f(0.078,0.094,0.024)*(1.+grain+chips),moss*(0.71-0.38*worn));
            normal+=vec2f(-k.y,k.z*0.5)*0.27+vec2f(chips,pores)*packed_soil;
            m.arm.g=mix(m.arm.g,0.87,max(moss,packed_soil));
        }
    }else{
        let striation=select(vein,chips,layer==5u);
        let wood=1.+grain*0.81+chips*0.47+striation*0.84+pores*0.48;
        let wear=smoothstep(0.06,0.48,pores+chips*0.35);
        reflectance=mix(reflectance,vec3f(0.099,0.062,0.032),wear*0.35)*max(0.07,wood);
        cavity=mix(0.41,1.,smoothstep(-0.003,0.005,v.local.y));
        normal=vec2f(chips*0.57+grain*0.76,striation*1.16);
    }
    m.base=vec4f(max(reflectance,vec3f(0.003))*mix(cavity,1.,0.56),m.base.a);
    m.normal=safe_unit(m.normal+vec3f(normal*0.65,0.));
    m.arm.r*=cavity;
    return m;
}
// Projected UVs are measured in metres in the unbroken model. Both sides
// of the same cut sample the same patch, even as the rigid bodies spin.
fn broken_surface(v:Raster,kind:u32,s:Surface)->Surface{
    var m=s;
    let p=v.uv;
    let pixel=max(length(dpdx(p)),length(dpdy(p)));
    let near=1.-smoothstep(0.0007,0.004,pixel);
    let mid=1.-smoothstep(0.002,0.013,pixel);
    let wide=1.-smoothstep(0.01,0.067,pixel);
    let bend=vec2f(noise(p*19.),noise(p*29.+8.1))-0.5;
    let q=p+0.004*bend;
    let grain=(noise(q*587.)-0.5)*near;
    let chips=vec2f(noise(q*165.),noise(q*183.+5.1))-0.5;
    var relief=vec2f(grain,grain*0.65)+mid*chips;
    var diffuse=1.+0.52*grain+0.39*mid*chips.y;
    if kind==12u {
        // Fresh granular stone with rough fracture ridges.
        let facet=(noise(p*36.+bend*1.1)-0.5)*wide;
        let crystals=smoothstep(0.25,0.57,grain+chips.y*mid)*near;
        diffuse*=0.95+0.74*facet+0.37*crystals;
        m.arm.g*=1.-0.34*crystals;
        relief+=vec2f(facet,noise(p*65.+4.)-0.5)*wide;
    }else if kind==13u{
        // Split wood. Maintain long fibres at oblique viewing angles.
        let t=p.y+0.006*bend.y+0.0011*noise(q*82.);
        let rings=sin(579.*t)*mid;
        let fibres=(noise(vec2f(p.x*24.,t*727.))-0.5)*near;
        diffuse*=0.88+0.15*rings+fibres*0.78+bend.x*wide*0.19;
        relief=vec2f(grain*0.44,0.25*rings+fibres*1.2+0.12*mid*chips.x);
    }else if kind==14u{
        // Smeared alloy and specks at the shear front.
        let rake=vec2f(q.x+q.y*0.35,q.y-q.x*0.35);
        let scrape=(noise(rake*vec2f(31.,512.))-0.5)*near;
        let bruise=(noise(rake*vec2f(24.,94.)+bend*1.3)-0.5)*mid;
        let shear=(noise(q*61.)-0.5)*wide;
        diffuse=1.+0.66*scrape+0.35*bruise+shear*0.29+grain*0.31;
        relief=vec2f(grain*0.4+shear*0.48,0.78*scrape+0.55*bruise+mid*chips.y*0.45);
        m.arm.g*=1.12-0.69*scrape+0.34*shear;
    }else{
        // Porous fill with exposed pockets and a fibrous binder.
        let pits=smoothstep(0.08,0.46,mid*chips.x+grain*0.64);
        diffuse*=0.94+0.29*wide*bend.x-pits*0.7;
        m.arm.r*=1.-pits*0.56;
        relief+=vec2f(pits*0.5,grain);
    }
    m.base*=vec4f(vec3f(max(0.04,diffuse)),1.);
    m.normal=safe_unit(m.normal+vec3f(relief*0.79,0.));
    return m;
}
// Each level stores the marks that fit in half a grid cell. The conservative
// table also contains hash collisions. Confirm the owner, instance and sphere
// before using a record. Overlaps use the strongest mark, never repeated darkening.
@group(0) @binding(8) var<storage,read> stains:array<u32>;
struct Stain {
    tint:vec3f,
    strength:f32,
    roughness:f32,
    relief:f32,
}
fn contact_stain(p:vec3f,owner:u32,instance:u32)->Stain {
    var hit=Stain(vec3f(0.),0.,0.,0.);
    let mask=stains[0];
    if mask==0u {return hit;}
    var bits=stains[1u+(owner&511u)];
    while bits!=0u {
        let level=countTrailingZeros(bits);
        bits&=bits-1u;
        let cell=bitcast<vec3u>(vec3i(floor(p*(16./f32(1u<<level)))));
        let h=cell.x*0x8da6b343u ^ cell.y*0xd8163841u ^ cell.z*0xcb1ab31fu ^
            owner*0x9e3779b9u ^ level*0x85ebca6bu;
        let bucket=513u+((h^(h>>16u))&mask);
        let start=stains[bucket];
        let end=min(start+96u,stains[bucket+1u]);
        for(var i=start;i<end;i++){
            let offset=stains[i];
            if stains[offset+4u]!=owner || stains[offset+5u]!=instance {continue;}
            let center=bitcast<vec3f>(vec3u(stains[offset],stains[offset+1u],stains[offset+2u]));
            let v=p-center;
            let d=dot(v,v)*bitcast<f32>(stains[offset+3u]);
            if d>=1. {continue;}
            let color=unpack4x8unorm(stains[offset+6u]);
            let detail=unpack4x8unorm(stains[offset+7u]);
            let k=(1.-smoothstep(1.-max(0.01,detail.z),1.,d))*color.a;
            if k>hit.strength {hit=Stain(color.rgb*color.rgb,k,detail.x,detail.y);}
        }
    }
    return hit;
}
struct GBuffer {
    @location(0) color:vec4f,
    @location(1) normal:vec4f,
    @location(2) light:vec4f,
    @location(3) id:u32,
    @location(4) motion:vec2f,
}
// Literal paths let the driver remove unneeded terrain and alpha work.
@fragment fn solid_fs(v:Raster,@builtin(front_facing) front:bool)->GBuffer {return shade(v,front,0u);}
@fragment fn land_fs(v:Raster,@builtin(front_facing) front:bool)->GBuffer {return shade(v,front,1u);}
@fragment fn coated_fs(v:Raster,@builtin(front_facing) front:bool)->GBuffer {return shade(v,front,4u);}
@fragment fn geometry_fs(v:Raster,@builtin(front_facing) front:bool)->GBuffer {return shade(v,front,2u);}
@fragment fn cutout_fs(v:Raster,@builtin(front_facing) front:bool)->GBuffer {return shade(v,front,3u);}
fn shade(v:Raster,front:bool,path:u32)->GBuffer {
    let o=objects[v.index];
    var s:Surface;
    let tex_dx=dpdx(v.uv)*o.detail.xy;
    let tex_dy=dpdy(v.uv)*o.detail.xy;
    let is_land=path==1u;
    var substrate=o;
    var point=v;
    var coat=select(0.,1.,is_land);
    let width=1.5*sq(f32(o.flags.w>>25u)/127.);
    if (path==2u || path==4u) && width>0. && frame.land.w!=0u {
        substrate=objects[frame.land.x];
        let grid=substrate.model[0];
        let p=v.world;
        let uv=p.xz/grid.z+grid.w*0.5;
        let range=dot(p-frame.eye.xyz,p-frame.eye.xyz);
        if range<784. && all(uv>=vec2f(0.)) && all(uv<=vec2f(grid.w)) {
            // Coarse rejection avoids evaluating height layers on the crown
            // or the high side of a boulder. All remaining work is local.
            let cell=vec2u(round(uv));
            let h=land[cell.x+cell.y*(u32(grid.w)+1u)].height;
            if p.y-h<width+grid.z*1.25+0.16 {
                let g=ground_at(uv,substrate,false,false);
                let gap=(p.y-g.world.y)*max(0.23,g.normal.y);
                // Break the boundary into fine deposits. The edge follows
                // the same displaced surface, including compression and rims.
                let q=p.xz+p.y*vec2f(0.43,-0.85);
                let grit=noise(q*91.+2.7);
                let deposit=0.46+0.46*noise(q*11.)+0.23*grit;
                let line=gap/width/deposit;
                let film=(1.-smoothstep(-0.035,1.,line));
                coat=film*(1.-smoothstep(282.,784.,range));
                if coat>0. {
                    point.world=g.world;
                    point.normal=g.normal;
                    point.color=g.weights;
                    point.local=g.tint;
                    point.uv=g.masks;
                    point.elevation=g.surface;
                }
            }
        }
    }
    var form=vec3f(0.);
    var ground:Surface;
    var bed_height=0.;
    var pressure=vec4f(0.);
    if coat>0. {
        if substrate.flags.z!=0u && substrate.model[1].z>0. {
            let dist=length(vec3f(point.world.xz-frame.eye.xz,substrate.model[1].w));
            form=soil_form(point.world.xz,point.color,substrate)*(1.-smoothstep(0.61*substrate.model[1].z,substrate.model[1].z,dist));
        }
        pressure=pressure_at(point.world.xz);
        let compact=compaction(pressure);
        form=form*(1.-0.64*compact)+pressure.xyz;
        ground=terrain(point,substrate,form,compact,&bed_height);
        if pressure.w>0. {
            let k=pressure.w;
            ground.base*=vec4f(mix(vec3f(1.),vec3f(0.51,0.48,0.43),k),1.);
            ground.normal=safe_unit(vec3f(ground.normal.xy*(1.-0.462*compact),ground.normal.z));
            ground.arm.g=mix(ground.arm.g,0.638,0.49*k);
            ground.arm.r*=1.-0.165*k;
        }
    }
    if is_land {
        s=ground;
    } else {
        if (o.flags.w&512u)!=0u {
            s=bark(v,v.uv*o.detail.xy,f32((o.flags.w>>11u)&127u)/127.,(o.flags.w&1024u)!=0u);
        }else{s=sampled(v.uv*o.detail.xy,0);}
        let debris=(o.flags.w>>20u)&15u;
        if debris==7u && (o.flags.w&(1u<<24u))!=0u {
            // A scan provides reflectance. Keep the procedural colour
            // variation and cavity tint relative to the underlying wood.
            let color=v.color.rgb/vec3f(0.089,0.043,0.018);
            s.base*=vec4f(mix(color,vec3f(luma(color)),0.51),1.);
        }else{s.base*=v.color;}
        if debris>=12u {s=broken_surface(v,debris,s);}
        else if debris!=0u {s=litter_material(v,debris,s);}
    }
    let base=s.base*o.base;
    var n=safe_unit(v.normal-vec3f(form.y,0.,form.z)*select(0.,v.normal.y,is_land));
    if !front { n=-n; }
    let t=safe_unit(v.tangent.xyz-n*dot(n,v.tangent.xyz));
    let b=cross(n,t)*v.tangent.w;
    let tn=vec3f(s.normal.xy*select(o.surface.z,1.,is_land),s.normal.z);
    n=safe_unit(mat3x3f(t,b,n)*tn);
    let variance=max(0.,1.-length(s.normal))*0.36+max(dot(dpdx(n),dpdx(n)),dot(dpdy(n),dpdy(n)))*0.27;
    var rough=clamp(sqrt(sq(s.arm.g*o.surface.x)+variance),0.045,1.);
    var metal=select(clamp(s.arm.b*o.surface.y,0.,1.),0.,o.flags.y==1u);
    var albedo=base.rgb;
    // Local-space stains stay anchored on moving panels. Fade the finest pitting
    // at distance instead of sampling frequencies above the pixel footprint.
    let wear=select(f32((o.flags.w>>1u)&255u)/255.,0.,is_land);
    let footprint=max(length(dpdx(v.local)),length(dpdy(v.local)));
    // Only alpha-tested paths can discard. Keep derivatives together before
    // rejecting fragments so opaque materials retain early depth rejection.
    if (path==2u || path==3u) && base.a<o.surface.w {discard;}
    if wear>0. && ((o.transmission>>24u)&127u)==0u && luma(o.emission.rgb)<0.01 && rough>0.22 {
        let p=v.local;
        let q=vec2f(p.x-p.z*0.73,p.y+0.13*p.z);
        let stain=noise(q*vec2f(29.,2.9)+3.1*noise(q*vec2f(6.8,0.53)));
        let patches=noise(q*vec2f(5.2,5.7)+noise(q*35.)*0.35);
        let grain=(noise(q*202.)-0.5)*(1.-smoothstep(0.0035,0.019,footprint));
        let pin=(noise(q*81.)-0.5)*(1.-smoothstep(0.01,0.046,footprint));
        let patina=smoothstep(0.44,0.84,0.36*stain+0.55*patches+0.17*pin+0.22*(1.-v.color.x));
        let erosion=smoothstep(0.6,0.84,0.65*stain+0.25*patches+pin*0.31+grain*0.28);
        let iron=mix(vec3f(0.19,0.071,0.022),vec3f(0.048,0.024,0.016),stain);
        let color=mix(albedo*(1.04+0.15*grain+0.09*pin-0.55*patina),iron,erosion*0.75);
        albedo=mix(albedo,color,wear);
        rough=clamp(rough+wear*(0.09+patina*0.21+grain*0.085+erosion*0.123),0.05,1.);
        n=safe_unit(n+wear*(t*grain+b*pin)*0.091);
    }
    var condition=vec3f(0.);
    let coating=o.transmission;
    if !is_land && coating>0u && coating<0x1000000u {
        let profile=vec4f(f32(coating&63u)/63.,f32((coating>>6u)&31u)/31.,
                          f32((coating>>11u)&63u)/63.,f32((coating>>17u)&31u)/31.);
        let coat_layer=coat_material(v,albedo,rough,metal,s.arm.r,footprint,profile,coating>>22u);
        albedo=coat_layer.tint;
        rough=coat_layer.rough;
        metal=coat_layer.metal;
        s.arm.r=coat_layer.ambient;
        condition=coat_layer.masks;
        // Displaced surface gradient, without a tangent-space seam.
        let dx=dpdx(v.world);
        let dy=dpdy(v.world);
        let bitan=cross(dy,n);
        let tan=cross(n,dx);
        let area=dot(dx,bitan);
        let gradient=bitan*dpdx(coat_layer.depth)+tan*dpdy(coat_layer.depth);
        n=safe_unit(n-gradient*sign(area)/max(0.0000001,abs(area)));
    }
    if !is_land && coat>0. {
        let up=safe_unit(point.normal-vec3f(form.y,0.,form.z)*point.normal.y);
        let planar=safe_unit(vec3f(1.,0.,0.)-point.normal*point.normal.x);
        let tangent=safe_unit(planar-up*dot(up,planar));
        let north=cross(tangent,up);
        let contact_normal=safe_unit(mat3x3f(tangent,north,up)*ground.normal);
        n=safe_unit(mix(n,contact_normal,coat*0.89));
        albedo=mix(albedo,ground.base.rgb*substrate.base.rgb,coat);
        s.arm.r=mix(s.arm.r,ground.arm.r,coat);
        rough=mix(rough,ground.arm.g,coat);
        metal*=1.-coat;
    }
    let stain=contact_stain(select(v.world,vec3f(v.world.x,0.,v.world.z),is_land),o.flags.x,select(o.flags.y,0u,is_land));
    if stain.strength>0. {
        let close=1.-smoothstep(0.001,0.008,footprint);
        let mottling=volume_noise(v.world*49.)-0.5;
        let buds=(volume_noise(v.world*198.)-0.5)*close;
        let speckle=(volume_noise(v.world*629.)-0.5)*close;
        let k=stain.strength;
        let amount=clamp(k+(1.-k)*k*2.26*(mottling+buds+speckle*0.63),0.,1.);
        let tint=stain.tint*clamp(0.65+luma(albedo)*2.5,0.45,1.4)*
            max(0.1,1.+0.69*mottling+0.82*buds+0.92*speckle);
        albedo=mix(albedo,tint,amount);
        rough=mix(rough,stain.roughness,amount);
        metal*=1.-amount;
        s.arm.r*=1.-amount*(0.16-0.23*buds);
        n=safe_unit(n+(t*(buds+mottling*0.27)+b*(speckle-buds*0.42))*stain.relief*amount);
    }
    let wet=clamp(frame.weather.y+point.uv.y*coat+frame.water.x*(1.-smoothstep(-0.05,0.22,v.world.y-frame.water.y)),0.,1.);
    if coat>0.001 && wet>0.001 {
        // Separate absorbed water from free water. A coarse grain may be
        // dark and porous with the water meniscus still below its crest.
        let cavity=clamp(0.86-ground.arm.r,-0.14,0.7);
        let hollow=clamp(-1.15*bed_height-form.x*10.8+cavity*0.33,-0.42,0.43);
        let retention=smoothstep(0.53,0.949,point.normal.y)*coat;
        let load=smoothstep(0.01,0.42,wet);
        let moisture=clamp(wet+retention*load*(hollow+0.11*pressure.w),0.,1.);
        let porosity=smoothstep(0.39,0.9,rough)*0.55+0.45;
        let soil=vec3f(1.)-vec3f(0.407,0.46,0.497)*porosity*moisture;
        let head=moisture+0.39*load*hollow+0.06*pressure.w;
        let film=smoothstep(0.66,1.094,head)*retention*load;
        albedo*=soil;
        rough=mix(rough,min(rough,0.57),moisture);
        rough=mix(rough,min(rough,0.167),film);
        n=safe_unit(mix(n,safe_unit(mix(point.normal,vec3f(0.,1.,0.),0.69)),0.83*film));
    }else{
        albedo*=1.-0.37*wet;
        rough=mix(rough,min(rough,0.18),wet);
    }
    if frame.weather.w>0.001 {
        let amount=smoothstep(0.44,0.86,n.y+0.22*noise(v.world.xz*2.))*frame.weather.w;
        albedo=mix(albedo,vec3f(0.76,0.82,0.9),amount);
        rough=mix(rough,0.7,amount);
    }
    var optical=o.transmission&0x7f000000u;
    var glow=select(max(o.emission.rgb*s.glow,vec3f(0.)),s.glow,o.flags.y==1u);
    if !is_land && optical!=0u && (o.transmission>>31u)!=0u {
        // The alpha of the color scan never punches holes in a leaf.
        // Coverage stays in the base texture. The linear amount mask
        // controls only the fraction of diffuse energy that crosses it.
        let uv=v.uv*o.detail.xy;
        let map=textureSampleGrad(through_map,tex_sampler,uv,0,tex_dx,tex_dy);
        optical=u32(round(f32(optical>>24u)*map.a))<<24u;
        glow=store_sheet(sheet_factor(o.transmission)*map.rgb,glow);
    }
    let bits=optical|select(o.flags.w<<31u,0u,is_land);
    let old_uv=v.last.xy/max(v.last.w,0.0001)*vec2f(0.5,-0.5)+0.5;
    let motion=v.pos.xy*frame.resolution.zw-frame.temporal.xy-old_uv;
    if o.flags.y==1u && v.uv.x>=0. {
        let amount=clamp(v.uv.x,0.,1.);
        let ramp=mix(vec3f(0.007,0.025,0.054),vec3f(0.026,0.39,0.45),smoothstep(0.,0.5,amount));
        glow=mix(ramp,vec3f(0.98,0.76,0.094),smoothstep(0.5,1.,amount));
        albedo=vec3f(luma(albedo))*0.15;
        rough=1.;
    }
    if frame.modes.x==27u {glow=condition;}
    if frame.modes.x==26u {glow=vec3f(0.);}
    if frame.modes.x==23u {glow=select(vec3f(flexibility(o.flags.w),sqrt(max(0.,v.elevation)),0.),vec3f(0.),is_land);}
    if frame.modes.x==14u {glow=vec3f(select(coat,0.,is_land),select(0.,1.,is_land),0.);}
    if frame.modes.x==16u {
        glow=vec3f(0.);
        if coat>0. {glow.x=bank_mask(point,substrate)*coat*(1.-compaction(pressure));}
    }
    if frame.modes.x==17u {
        glow=ground.glow*coat;
        s.arm.r=coat;
    }
    if frame.modes.x==20u {
        let change=sediment(point.uv.x)*coat;
        glow=vec3f(max(-change,0.),max(change,0.),0.);
    }
    if frame.modes.x==15u {glow=vec3f(pressure.w,max(0.,-pressure.x)*32.,max(0.,pressure.x)*150.);}
    return GBuffer(vec4f(albedo,metal),vec4f(n,rough),vec4f(glow,s.arm.r),(v.index+1u)|bits,clamp(motion,vec2f(-2.),vec2f(2.)));
}

// Blended layers draw after opaque lighting, still in scene-linear HDR.
// Closed shells submit their inside before the outside. A later pass records
// the nearest covered surface for focus, editor selection and reprojection.
fn coverage(v:Raster,o:Object)->f32 {
    let alpha=textureSample(base_map,tex_sampler,v.uv*o.detail.xy,0).a;
    return clamp(alpha*o.base.a*v.color.a,0.,1.);
}
@fragment fn glass_depth(v:Raster,@builtin(front_facing) front:bool)->GBuffer {
    let a=coverage(v,objects[v.index]);
    let g=shade(v,front,2u);
    if a<0.015{discard;}
    return g;
}
fn forward_layer(v:Raster,front:bool)->vec4f {
    let o=objects[v.index];
    let a=coverage(v,o);
    let g=shade(v,front,2u);
    let glass=o.surface.w < -1.5;
    let unlit=(o.flags.w&1u)!=0u;
    let eye=safe_unit(frame.eye.xyz-v.world);
    let wear=f32((o.flags.w>>1u)&255u)/255.;
    let st=vec2f(v.local.x+v.local.z*0.81,v.local.y);
    let footprint=max(length(dpdx(v.local)),length(dpdy(v.local)));
    var n=g.normal.xyz;
    var rough=g.normal.w;
    var dust=0.;
    if glass && wear>0. {
        let broad=noise(st*6.1);
        let streaks=noise(st*vec2f(72.,3.3)+broad);
        let fine=noise(st*188.);
        let thin=1.-smoothstep(0.003,0.022,footprint);
        dust=wear*smoothstep(0.52,0.86,0.45*broad+0.37*streaks+0.18*mix(0.5,fine,thin));
        rough=clamp(rough+dust*0.32,0.03,0.98);
        let slope=vec2f(broad-0.5,streaks-0.5)*0.021*wear;
        n=safe_unit(n+v.tangent.xyz*slope.x+cross(n,v.tangent.xyz)*slope.y);
    }
    let nv=clamp(abs(dot(n,eye)),0.,1.);
    let dir=specular_direction(n,eye,rough);
    let r=rotate_sky(dir);
    let uv=vec2f(atan2(r.x,-r.z)/TAU+0.5,acos(clamp(r.y,-1.,1.))/PI);
    let sky=textureSampleLevel(panorama,local_filter,uv,sky_mip(rough));
    let ambient=filtered_radiance(sky)*frame.sun_color.w;
    let env=local_radiance(v.world,dir,rough,ambient);
    let base=g.color.rgb;
    let fog=transmittance(frame.eye.xyz,v.world);
    let haze=frame.fog.rgb*(0.22+frame.sun_color.w*0.73);
    var opacity=a;
    var color=base;
    if glass {
        // Two air/glass interfaces with incoherent internal reflections.
        let f=0.042+0.958*pow5(1.-nv);
        let fresnel=2.*f/(1.+f);
        let absorbed=1.-pow(1.-a,1./sqrt(0.567+0.433*nv*nv));
        let diffuse=min(1.,absorbed+0.31*dust);
        let reflected=fresnel*select(0.35,1.,front)*(1.-0.66*rough);
        opacity=reflected+(1.-reflected)*diffuse;
        let tint=base*(0.11+irradiance(n)*frame.sun_color.w*0.39);
        color=env*reflected+tint*(diffuse*(1.-reflected))+dust*vec3f(0.105,0.079,0.045);
    }else if !unlit {
        let spec=mix(vec3f(0.04),base,g.color.a);
        let fresnel=spec+(vec3f(1.)-spec)*pow5(1.-nv);
        let nl=dot(n,frame.sun.xyz);
        let sun=frame.sun_color.rgb*(frame.sun.w/PI);
        var diffuse=base*(irradiance(n)*frame.sun_color.w+sun*max(nl,0.));
        if g.light.g<0.{
            let transmitted=sheet_color(g.light.rgb)*(irradiance(-n)*frame.sun_color.w+sun*max(-nl,0.));
            diffuse=mix(diffuse,transmitted,f32((g.id>>24u)&127u)/127.);
        }
        color=a*(diffuse*(1.-g.color.a)+env*fresnel);
    }else{
        color=base*a;
    }
    if a<=0.001{discard;}
    if frame.air.x>0.{
        let air=integrated_air(v.pos.xy*frame.resolution.zw,v.world);
        return vec4f(air.rgb*opacity+(color+emitted(g.light.rgb)*a)*air.a,opacity);
    }
    return vec4f(mix(haze*opacity,color+emitted(g.light.rgb)*a,fog),opacity);
}
@fragment fn glass_fs(v:Raster,@builtin(front_facing) front:bool)->@location(0) vec4f {
    return forward_layer(v,front);
}
