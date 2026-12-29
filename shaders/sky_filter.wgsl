// Linear radiance premultiplied by the hemisphere mask. Keeping the mask in
// alpha lets artists change the ground colour without refiltering the sky.
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var result:texture_storage_2d<rgba16float,write>;
@group(0) @binding(2) var linear:sampler;
@group(0) @binding(3) var<storage,read> lobe:array<vec4f>;
const PI=3.141592653589793;
const TAU=2.*PI;

// Equirectangular texels near a pole represent less solid angle than those
// at the equator. Fractional footprints keep the last row of odd HDR maps.
@compute @workgroup_size(8,8)
fn reduce(@builtin(global_invocation_id) id:vec3u){
    let size=textureDimensions(result);
    if any(id.xy>=size){return;}
    let extent=vec2f(textureDimensions(source));
    let step=extent/vec2f(size);
    let lo=vec2f(id.xy)*step;
    let hi=min(extent,vec2f(id.xy+1u)*step);
    var sum=vec4f(0.);
    var mass=0.;
    for(var y=u32(lo.y);y<u32(ceil(hi.y));y++){
        let a=max(lo.y,f32(y))*PI/extent.y;
        let b=min(hi.y,f32(y+1u))*PI/extent.y;
        let latitude=sin(0.5*(a+b))*sin(0.5*(b-a));
        for(var x=u32(lo.x);x<u32(ceil(hi.x));x++){
            let w=latitude*(min(hi.x,f32(x+1u))-max(lo.x,f32(x)));
            sum+=w*textureLoad(source,vec2i(i32(x),i32(y)),0);
            mass+=w;
        }
    }
    textureStore(result,vec2i(id.xy),sum/max(mass,1.e-15));
}

// Gather the angular extent of each microfacet sample from the area pyramid.
// The azimuth tangent is continuous across the wrapped meridian.
@compute @workgroup_size(8,8)
fn convolve(@builtin(global_invocation_id) id:vec3u){
    let size=textureDimensions(result);
    if any(id.xy>=size){return;}
    let uv=(vec2f(id.xy)+0.5)/vec2f(size);
    let a=(uv.x-0.5)*TAU;
    let b=uv.y*PI;
    let normal=vec3f(sin(a)*sin(b),cos(b),-cos(a)*sin(b));
    let x=vec3f(cos(a),0.,sin(a));
    let y=cross(normal,x);
    let basis=mat3x3f(x,y,normal);
    var sum=vec4f(0.);
    var mass=0.;
    for(var i=0u;i<arrayLength(&lobe);i++){
        let tap=lobe[i];
        let dir=basis*tap.xyz;
        let st=vec2f(atan2(dir.x,-dir.z)/TAU+0.5,acos(clamp(dir.y,-1.,1.))/PI);
        let level=max(0.,tap.w-0.25*log2(max(1.e-6,1.-dir.y*dir.y)));
        sum+=textureSampleLevel(source,linear,st,level)*tap.z;
        mass+=tap.z;
    }
    textureStore(result,vec2i(id.xy),sum/max(0.00001,mass));
}
