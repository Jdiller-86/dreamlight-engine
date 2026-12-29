@group(1) @binding(4) var scene_depth:texture_depth_2d;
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
    if kind==5u || kind==0u {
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
    if kind==2u {
        alpha*=0.63*(0.56+noise(v.uv*4.+age));
        return vec4f(v.tint.rgb*alpha,alpha);
    }
    if kind==5u {alpha*=0.50;}
    return vec4f(v.tint.rgb*alpha,0.);
}
