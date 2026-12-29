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

fn fog_ray(uv:vec2f)->vec3f {
    let q=reconstruct(uv+frame.temporal.xy,0.55)-frame.eye.xyz;
    return q/max(0.00001,-(frame.view*vec4f(q,0.)).z);
}
fn clouds(p:vec3f)->f32 {
    let a=textureSampleLevel(noise_field,repeat_field,p/64.,0.).x;
    let b=textureSampleLevel(noise_field,repeat_field,(p.zyx*2.47+15.37)/64.,0.).x;
    return smoothstep(0.14,0.86,mix(a,b,0.29))*2.;
}
fn directional(p:vec3f,d:f32)->f32 {
    if d>frame.splits.z{return 1.;}
    let layer=select(select(2,1,d<frame.splits.y),0,d<frame.splits.x);
    let q=(frame.cascades[layer]*vec4f(p,1.)).xyz*vec3f(0.5,-0.5,1.)+vec3f(0.5,0.5,0.);
    if any(q<vec3f(0.))||any(q>vec3f(1.)){return 1.;}
    return textureSampleCompareLevel(sun_maps,sun_test,q.xy,layer,q.z);
}
fn henyey(g:f32,mu:f32)->f32 {
    return (1.-g*g)/(4.*PI*pow(max(0.0025,1.+g*g-2.*g*mu),1.5));
}
fn illuminate(p:vec3f,dir:vec3f,dist:f32)->vec3f {
    let ambient=frame.fog.rgb*(0.22+frame.sun_color.w*0.73);
    let g=frame.atmosphere.y;
    let sun=directional(p,dist)*frame.sun.w*frame.water_color.w*henyey(g,dot(dir,frame.sun.xyz));
    var light=ambient+frame.sun_color.rgb*sun;
    if frame.air.w>0. {
        for(var i=0u;i<frame.counts.x;i++) {
            let lamp=lights[i];
            let delta=lamp.position.xyz-p;
            let d2=dot(delta,delta);
            let r2=max(0.001,sq(lamp.position.w));
            if d2>=r2{continue;}
            let l=delta*inverseSqrt(max(0.0001,d2));
            var attenuation=sq(1.-sq(d2/r2))/max(0.09,d2);
            if lamp.direction.w>=-1. {
                let edge=lamp.direction.w;
                attenuation*=smoothstep(edge,mix(edge,1.,0.36),dot(-l,lamp.direction.xyz));
            }
            let phase=henyey(g*0.78,dot(l,dir));
            light+=lamp.color.rgb*(lamp.color.w*phase*attenuation*frame.air.w);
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
    let position=origin+ray*(frame.air.x*sq(center.z/f32(dims.z)));
    let id=hash12(vec2f(cell.xy)+f32(cell.z)*0.487);
    var jitter=vec3f(0.);
    if frame.temporal.w>=0. {
        jitter=fract(vec3f(id)+frame.temporal.z*vec3f(0.75487766,0.56984029,0.61803399))-0.5;
    }
    let sample_ray=fog_ray((center.xy+jitter.xy*0.88)/vec2f(dims.xy));
    let offset=sample_ray*(frame.air.x*sq((center.z+jitter.z)/f32(dims.z)));
    let dist=length(offset);
    let p=origin+offset;
    let value=medium(p,dist);
    if value.a<=0.000001 {
        textureStore(result,index,vec4f(0.));
        return;
    }
    var light=vec4f(value.rgb*illuminate(p,safe_unit(offset),dist),value.a);
    if frame.temporal.w>0. && layers.controls.y>0. {
        // Previous clip.w is forward distance, independent of the FOV.
        let h=frame.prev_vp*vec4f(position,1.);
        if h.w>0. && h.w<frame.air.x {
            let coord=vec3f(h.xy/h.w*vec2f(0.5,-0.5)+0.5,sqrt(h.w/frame.air.x));
            if all(coord.xy>vec2f(0.)) && all(coord.xy<vec2f(1.)){
                let past=textureSampleLevel(prior,trilinear,coord,0.);
                let change=abs(light.w-past.w)/max(0.00001,max(light.w,past.w));
                let gain=min(layers.controls.y,frame.temporal.w/(frame.temporal.w+1.));
                light=mix(light,past,gain*(1.-smoothstep(0.12,0.75,change)));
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
    for(var i=0;i<i32(dims.z);i++){
        let cell=textureLoad(prior,vec3i(pixel,i),0);
        let ds=(2.*f32(i)+1.)*step;
        let thickness=ds*cell.w;
        let tr=exp(-thickness);
        let scale=select((1.-tr)/max(0.000001,cell.w),ds*(1.-0.5*thickness),thickness<0.0001);
        sum+=cell.rgb*(T*scale);
        T*=tr;
        textureStore(result,vec3i(pixel,i+1),vec4f(min(sum,vec3f(60000.)),T));
    }
}
