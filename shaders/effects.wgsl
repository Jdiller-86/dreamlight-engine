@group(1) @binding(4) var scene_depth:texture_depth_2d;
@group(2) @binding(2) var sprite_filter:sampler;
@group(2) @binding(4) var air_field:texture_3d<f32>;
struct ParticleVertex {
    @builtin(position) clip:vec4f,
    @location(0) tint:vec4f,
    @location(1) uv:vec2f,
    @location(2) data:vec2f,
}
@vertex fn sprite_vs(@builtin(vertex_index) index:u32,@location(0) p:vec4f,@location(1) tint:vec4f,@location(2) motion:vec4f)->ParticleVertex {
    let q=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),vec2f(-1.,-1.),vec2f(1.,1.),vec2f(-1.,1.))[index];
    let basis=transpose(frame.view);
    let right=basis[0].xyz;
    let up=basis[1].xyz;
    let kind=u32(motion.w);
    var pos=p.xyz+(right*q.x+up*q.y)*p.w;
    if kind==7u {
        let dir=motion.xyz*0.0018;
        let across=cross(dir,p.xyz-frame.eye.xyz);
        let side=select(right,safe_unit(across),dot(across,across)>0.000000001);
        let axis=safe_unit(cross(p.xyz-frame.eye.xyz,side));
        pos=p.xyz+side*q.x*p.w+(dir+axis*p.w)*q.y;
    }else if kind==5u || kind==0u {
        let direction=motion.xyz*select(0.014,0.009,kind==5u);
        let side=safe_unit(cross(direction,p.xyz-frame.eye.xyz));
        pos=p.xyz+side*q.x*p.w+(direction+up*p.w)*q.y;
    }
    return ParticleVertex(frame.vp*vec4f(pos,1.),tint,q,vec2f(motion.w,distance(p.xyz,frame.eye.xyz)));
}
@fragment fn sprite_fs(v:ParticleVertex)->@location(0) vec4f {
    let z=textureLoad(scene_depth,vec2i(v.clip.xy),0);
    if v.clip.z>z {discard;}
    let point=reconstruct(v.clip.xy*frame.resolution.zw,z);
    let soft=smoothstep(0.,0.2,distance(point,frame.eye.xyz)-v.data.y);
    let shape=max(0.,1.-dot(v.uv,v.uv));
    let kind=u32(v.data.x);
    let age=v.tint.a;
    var alpha=shape*shape*(1.-age)*soft;
    if kind==2u || kind==3u || kind==6u {alpha*=smoothstep(0.,0.21,age);}
    var air=vec4f(0.,0.,0.,1.);
    if frame.air.x>0.{
        let coord=air_coordinate(v.clip.xy*frame.resolution.zw,1./v.clip.w,vec3f(textureDimensions(air_field)));
        air=textureSampleLevel(air_field,sprite_filter,coord,0.);
    }
    if kind==7u {
        let edge=smoothstep(0.,0.013,distance(point,frame.eye.xyz)-v.data.y);
        let light=0.34+1.48*exp(-7.2*dot(v.uv-vec2f(0.18,-0.37),v.uv-vec2f(0.18,-0.37)));
        let a=edge*shape*(1.-age)*0.67;
        return vec4f((v.tint.rgb*light*air.a+air.rgb)*a,a);
    }
    if kind==2u {
        alpha*=0.63*(0.56+noise(v.uv*4.+age));
        return vec4f((v.tint.rgb*air.a+air.rgb)*alpha,alpha);
    }
    if kind==5u {alpha*=0.50;}
    return vec4f(v.tint.rgb*(air.a*alpha),0.);
}
