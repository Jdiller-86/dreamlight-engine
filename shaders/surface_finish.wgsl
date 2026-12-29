// Periodic height differences give a metric tangent-space normal. Four
// horizon pairs at increasing radii estimate small scale self-occlusion.
@group(0) @binding(0) var colors:texture_2d<f32>;
@group(0) @binding(1) var heights:texture_2d<f32>;
@group(0) @binding(2) var<uniform> scale:vec4f;
@group(0) @binding(3) var diffuse:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(4) var normals:texture_storage_2d<rgba8unorm,write>;
@group(0) @binding(5) var arm:texture_storage_2d<rgba8unorm,write>;
fn srgb(c:vec3f)->vec3f{
    return select(c*12.92,1.055*pow(c,vec3f(1./2.4))-0.055,c>vec3f(0.0031308));
}
fn h(p:vec2i,size:vec2i)->f32{
    return textureLoad(heights,(p+size)&(size-1),0).w;
}
@compute @workgroup_size(8,8)
fn finish(@builtin(global_invocation_id) gid:vec3u){
    let size=vec2i(textureDimensions(colors));
    let p=vec2i(gid.xy);
    if any(p>=size){return;}
    let color=textureLoad(colors,p,0);
    let attr=textureLoad(heights,p,0);
    let slope=scale.x;
    let dx=h(p+vec2i(1,0),size)-h(p-vec2i(1,0),size);
    let dy=h(p+vec2i(0,1),size)-h(p-vec2i(0,1),size);
    let normal=normalize(vec3f(-dx*slope*0.5,dy*slope*0.5,1.));
    var horizon=0.;
    for(var i=0;i<4;i++) {
        let dir=array<vec2i,4>(vec2i(1,0),vec2i(1,1),vec2i(0,1),vec2i(-1,1))[i];
        var plus=-1e5;
        var minus=-1e5;
        for(var k=0;k<5;k++){
            let r=1<<u32(k);
            let inv=slope/(f32(r)*length(vec2f(dir)));
            plus=max(plus,(h(p+dir*r,size)-attr.w)*inv);
            minus=max(minus,(h(p-dir*r,size)-attr.w)*inv);
        }
        // Opposite slopes cancel on a tilted plane.
        horizon+=max(0.,plus*inverseSqrt(1.+plus*plus)+minus*inverseSqrt(1.+minus*minus));
    }
    let ao=attr.x*exp(-0.22*scale.y*horizon);
    textureStore(diffuse,p,vec4f(srgb(color.rgb),color.a));
    textureStore(normals,p,vec4f(normal*0.5+0.5,1.));
    textureStore(arm,p,vec4f(ao,attr.yzw));
}
