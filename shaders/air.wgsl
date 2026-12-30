// One froxel stores colored in-scattering per metre and scalar extinction.
// Each center is reprojected independently before any ray integration.
struct Medium {
    local:mat4x4f,
    tint:vec4f,       // particle albedo, extinction per metre
    detail:vec4f,     // edge feather, sphere, variation, inverse wavelength
    velocity:vec4f,
}
struct Layers {
    controls:vec4f,   // number of volumes, history gain, drift xz
    volumes:array<Medium,32>,
}
@group(1) @binding(0) var<uniform> layers:Layers;
@group(1) @binding(1) var sun_maps:texture_depth_2d_array;
@group(1) @binding(2) var sun_test:sampler_comparison;
@group(1) @binding(3) var prior:texture_3d<f32>;
@group(1) @binding(4) var trilinear:sampler;
@group(1) @binding(5) var noise_field:texture_3d<f32>;
@group(1) @binding(6) var repeat_field:sampler;
@group(1) @binding(7) var result:texture_storage_3d<rgba16float,write>;

// Projecting directions removes the camera translation. Reading the lens
// scales along its own axes keeps the froxel lattice independent of TAA.
fn fog_slope()->vec2f {
    let right=vec3f(frame.view[0].x,frame.view[1].x,frame.view[2].x);
    let up=vec3f(frame.view[0].y,frame.view[1].y,frame.view[2].y);
    return 1./vec2f((frame.vp*vec4f(right,0.)).x,(frame.vp*vec4f(up,0.)).y);
}
fn fog_ray(uv:vec2f)->vec3f {
    let v=vec3f((uv*vec2f(2.,-2.)+vec2f(-1.,1.))*fog_slope(),-1.);
    return (vec4f(v,0.)*frame.view).xyz;
}
fn clouds(p:vec3f)->f32 {
    let a=textureSampleLevel(noise_field,repeat_field,p/64.,0.).x;
    let b=textureSampleLevel(noise_field,repeat_field,(p.zyx*2.47+15.37)/64.,0.).x;
    return smoothstep(0.14,0.86,mix(a,b,0.29))*2.;
}
// Average visibility along the cell and across the projected footprint.
// A single changing depth sample turned hard tree shadows on and off in
// whole columns. Rotate the sampling pattern by slice, never by frame.
fn directional(p:vec3f,dir:vec3f,half:f32,d:f32,foot:f32,slice:f32)->f32 {
    if d>frame.splits.z || frame.sun.w<=0. || frame.water_color.w<=0. {return 1.;}
    let layer=select(select(2,1,d<frame.splits.y),0,d<frame.splits.x);
    let basis=frame.cascades[layer];
    let proj=vec3f(0.5,-0.5,1.);
    let q=(basis*vec4f(p,1.)).xyz*proj+vec3f(0.5,0.5,0.);
    if any(q<vec3f(0.))||any(q>vec3f(1.)){return 1.;}
    let axis=(basis*vec4f(dir*half,0.)).xyz*proj;
    let radius=foot/(2.*frame.splits[layer]);
    let phase=2.399963*slice;
    var disk=vec2f(cos(phase),sin(phase))*radius;
    let rotate=mat2x2f(-0.7373689,0.6754903,-0.6754903,-0.7373689);
    let taps=select(5,select(8,12,frame.counts.y==3u),frame.counts.y>=2u);
    var sum=0.;
    for(var i=0;i<taps;i++){
        let t=(f32(i)+0.5)/f32(taps);
        let uvz=q+axis*(2.*t-1.);
        sum+=textureSampleCompareLevel(sun_maps,sun_test,uvz.xy+disk*sqrt(fract((f32(i)+0.5)*0.7548777)),layer,uvz.z);
        disk=rotate*disk;
    }
    return sum/f32(taps);
}
fn henyey(g:f32,mu:f32)->f32 {
    return (1.-g*g)/(4.*PI*pow(max(0.0025,1.+g*g-2.*g*mu),1.5));
}
fn lamp_air(lamp:Lamp,center:vec3f,dir:vec3f,half:f32,g:f32)->f32 {
    let d=lamp.position.xyz-center;
    let along=dot(d,dir);
    let t=clamp(along,-half,half);
    let closest=d-dir*t;
    let nearest=dot(closest,closest);
    let radius2=max(0.001,sq(lamp.position.w));
    if nearest>=radius2 {return 0.;}
    let edge=lamp.direction.w;
    if edge>=0. && dot(-d,lamp.direction.xyz)+half<edge*sqrt(nearest){return 0.;}
    // Integrate very small, bright lamps along this cell. A single depth
    // sample skips their cutoffs or picks the emitter's peak by chance.
    let extent=2.*half*inverseSqrt(max(0.012,nearest));
    let narrow=select(1.8,5.2,lamp.right.w>=0.);
    let k=clamp(u32(ceil(extent*narrow)),1u,8u);
    var sum=0.;
    for(var j=0u;j<k;j++){
        let delta=(2.*(f32(j)+0.5)/f32(k)-1.)*half;
        let offset=d-delta*dir;
        let d2=dot(offset,offset);
        if d2>=radius2 {continue;}
        let l=offset*inverseSqrt(max(0.0001,d2));
        var attenuation=beam(lamp,-l,trilinear);
        if attenuation<=0.00001 {continue;}
        attenuation*=lamp_visibility(lamp,center+delta*dir,vec3f(0.),l,sqrt(d2),sun_maps,sun_test,true);
        attenuation*=sq(1.-sq(d2/radius2))/max(0.09,d2);
        sum+=henyey(g*0.78,dot(l,dir))*attenuation;
    }
    return sum/f32(k);
}
fn illuminate(center:vec3f,dir:vec3f,dist:f32,half:f32,uv:vec2f,z:vec2f,foot:f32,slice:f32)->vec3f {
    let ambient=frame.fog.rgb*(0.22+frame.sun_color.w*0.73);
    let g=frame.atmosphere.y;
    let sun=directional(center,dir,half,dist,foot,slice)*frame.sun.w*frame.water_color.w*henyey(g,dot(dir,frame.sun.xyz));
    var light=ambient+frame.sun_color.rgb*sun;
    if frame.air.w>0. {
        if frame.cluster.z==0u {
            for(var i=0u;i<frame.counts.x;i++){
                let lamp=lights.lamps[i];
                light+=lamp.color.rgb*(lamp.color.w*lamp_air(lamp,center,dir,half,g)*frame.air.w);
            }
        }else{
            var local=light_list(uv,z);
            loop {
                let i=next_light(&local);
                if i>=frame.counts.x {break;}
                let lamp=lights.lamps[i];
                light+=lamp.color.rgb*(lamp.color.w*lamp_air(lamp,center,dir,half,g)*frame.air.w);
            }
        }
    }
    return light;
}
fn medium(p:vec3f,d:f32)->vec4f{
    let start=frame.atmosphere.x;
    var air=frame.fog.w*exp(-max(p.y-frame.water.y,0.)*frame.ground.w);
    air*=smoothstep(start,start+max(0.03,0.53*start),d);
    if air>0. && frame.air.y>0. {
        let drift=vec3f(layers.controls.z,0.,layers.controls.w);
        air*=mix(1.,clouds((p-drift*frame.eye.w)*frame.air.z),frame.air.y);
    }
    var value=vec4f(air);
    var clear=1.;
    // Clearing volumes reduce the final density, independent of entity order.
    for(var i=0u;i<u32(layers.controls.x);i++){
        let fog=layers.volumes[i];
        let q=abs((fog.local*vec4f(p,1.)).xyz);
        let cube=max(q.x,max(q.y,q.z));
        if cube>=1.{continue;}
        let r=select(cube,length(q),fog.detail.y>0.);
        var k=1.-smoothstep(1.-fog.detail.x,1.,r);
        if k<=0.{continue;}
        if fog.detail.z>0.{
            k*=mix(1.,clouds((p-fog.velocity.xyz*frame.eye.w)*fog.detail.w),fog.detail.z);
        }
        if fog.velocity.w>0.{
            clear*=max(0.,1.-k*fog.velocity.w);
        }else{
            value+=vec4f(fog.tint.rgb,1.)*(k*fog.tint.w);
        }
    }
    return value*clear;
}

@compute @workgroup_size(4,4,4)
fn scatter_air(@builtin(global_invocation_id) cell:vec3u){
    let dims=textureDimensions(result);
    if any(cell>=dims){return;}
    let index=vec3i(cell);
    let center=vec3f(cell)+0.5;
    let uv=center.xy/vec2f(dims.xy);
    let ray=fog_ray(uv);
    let origin=frame.eye.xyz;
    let segment=frame.air.x/sq(f32(dims.z));
    let bounds=segment*vec2f(sq(center.z-0.5),sq(center.z+0.5));
    let z=0.5*(bounds.x+bounds.y);
    let position=origin+ray*(segment*sq(center.z));
    let middle=origin+ray*z;
    let scale=length(ray);
    let dist=scale*z;
    let value=medium(middle,dist);
    if value.a<=0.000001 {
        textureStore(result,index,vec4f(0.));
        return;
    }
    let half=scale*segment*center.z;
    let footprint=1.55*z*fog_slope().y/f32(dims.y);
    let source=illuminate(middle,ray/scale,dist,half,uv+frame.temporal.xy,bounds,footprint,center.z);
    var light=vec4f(value.rgb*source,value.a);
    if frame.temporal.w>0. && layers.controls.y>0. {
        // Previous clip.w is forward distance, independent of the FOV.
        let h=frame.prev_vp*vec4f(position,1.);
        if h.w>0. && h.w<frame.air.x {
            let coord=vec3f(h.xy/h.w*vec2f(0.5,-0.5)+0.5,sqrt(h.w/frame.air.x));
            if all(coord.xy>vec2f(0.)) && all(coord.xy<vec2f(1.)){
                let past=textureSampleLevel(prior,trilinear,coord,0.);
                let change=abs(light.w-past.w)/max(0.00001,max(light.w,past.w));
                let gain=min(layers.controls.y,frame.temporal.w/(frame.temporal.w+1.));
                // A headlight can leave a column while the density stays
                // constant. Do not leave a bright trail in its wake.
                let radiance=max(luma(light.rgb),luma(past.rgb));
                let response=length(light.rgb-past.rgb)/(0.001+1.73*radiance);
                let reject=max(smoothstep(0.12,0.75,change),smoothstep(0.44,0.92,response));
                light=mix(light,past,gain*(1.-reject));
            }
        }
    }
    textureStore(result,index,min(light,vec4f(60000.)));
}

// The third dimension of the integral contains N+1 faces for N cells.
// Face zero is clear air. A trilinear sample interpolates the last segment.
@compute @workgroup_size(8,8,1)
fn integrate_air(@builtin(global_invocation_id) id:vec3u){
    let dims=textureDimensions(prior);
    if any(id.xy>=dims.xy){return;}
    let pixel=vec2i(id.xy);
    let ray=fog_ray((vec2f(pixel)+0.5)/vec2f(dims.xy));
    let step=length(ray)*frame.air.x/sq(f32(dims.z));
    var T=1.;
    var sum=vec3f(0.);
    textureStore(result,vec3i(pixel,0),vec4f(sum,T));
    let pitch=1./vec3f(dims);
    let coord=(vec2f(pixel)+0.5)*pitch.xy;
    // The four bilinear taps form a separable tent within one depth slice.
    // Filter the volume here, before integration, so solid silhouettes stay sharp.
    let delta=vec2f(0.52)*pitch.xy;
    for(var i=0;i<i32(dims.z);i++){
        let z=(f32(i)+0.5)*pitch.z;
        let cell=0.25*(
            textureSampleLevel(prior,trilinear,vec3f(coord+delta,z),0.)+
            textureSampleLevel(prior,trilinear,vec3f(coord-delta,z),0.)+
            textureSampleLevel(prior,trilinear,vec3f(coord+vec2f(-delta.x,delta.y),z),0.)+
            textureSampleLevel(prior,trilinear,vec3f(coord+vec2f(delta.x,-delta.y),z),0.));
        let ds=(2.*f32(i)+1.)*step;
        let thickness=ds*cell.w;
        let tr=exp(-thickness);
        let scale=select((1.-tr)/max(0.000001,cell.w),ds*(1.-0.5*thickness),thickness<0.0001);
        sum+=cell.rgb*(T*scale);
        T*=tr;
        textureStore(result,vec3i(pixel,i+1),vec4f(min(sum,vec3f(60000.)),T));
    }
}
