// Right-handed world in metres, +Y up, zero-to-one depth. Lighting is scene-linear.
struct Frame {
    vp: mat4x4f,
    inv_vp: mat4x4f,
    view: mat4x4f,
    cascades: array<mat4x4f,3>,
    eye: vec4f,          // world position, time
    sun: vec4f,          // towards sun, irradiance
    sun_color: vec4f,    // RGB, sky strength
    sky: vec4f,          // cos rotation, sin rotation, brightness, max mip
    ground: vec4f,       // RGB, fog height falloff
    fog: vec4f,          // RGB, density
    water: vec4f,        // enabled, height, ripples, reflection
    water_color: vec4f,  // RGB, shaft intensity
    weather: vec4f,      // wind, wetness, rain, snow
    resolution: vec4f,   // dimensions, reciprocal dimensions
    post: vec4f,         // exposure, saturation, contrast, temperature
    effects: vec4f,      // bloom, AO, vignette, sharpness
    lens: vec4f,         // focus, aperture, FXAA, near
    modes: vec4u,        // debug view, diffuse, tone curve, selected id
    splits: vec4f,       // cascade radii and inverse shadow size
    counts: vec4u,       // local lights, quality, grid, baking mode
    sh: array<vec4f,9>,
    prev_vp: mat4x4f,
    prev_eye: vec4f,
    temporal: vec4f,     // UV jitter, sequence number, accumulated sample count (-1 disables)
    atmosphere: vec4f,     // clear distance, phase anisotropy, sun angular radius tangent, probe bias
    gi_origin: vec4f,
    gi_step: vec4f,
    gi_dims: vec4u,
    land: vec4u,
    pages: array<vec4u,16>,
    detail_focus:vec4f, // loaded rig XZ, reach in metres, smallest cell fraction
    contact:vec4f, // world radius, solid thickness, bounce gain, water contacts
    grade:vec4f, // display look amount, ungraded fraction, local exposure, visualization
    meter:vec4f, // shadow lift, highlight protection, edge weight, fine contrast
    air:vec4f, // range (zero for analytic fog), variation, inverse scale, local lights
    ripples:array<vec4f,16>, // surface XYZ, age / pressure, length, speed, lifetime
    lamps:array<mat4x4f,12>,
    tiles:array<vec4f,12>,  // normalized offset, side, texel size
    cluster:vec4u, // screen columns, rows, words per mask, depth slices
}
// Fissured bark uses the same byte for a different purpose.
fn flexibility(bits:u32)->f32{
    return select(f32((bits>>10u)&255u)/255.,0.,(bits&512u)!=0u);
}
struct Object {
    model: mat4x4f,
    previous: mat4x4f,
    base: vec4f,
    emission: vec3f,
    transmission: u32, // filter RGB + strength + thin flag, or coating if high byte is zero
    surface: vec4f,
    detail: vec4f,
    flags: vec4u,
}
struct Lamp {
    position: vec4f,
    color: vec4f,
    direction: vec4f,
    right: vec4f, // orthogonal C0 axis and layer (-1 for analytic falloff)
    shadow: vec4f, // first face, world units per texel per metre, near clip, reserved
}
@group(0) @binding(10) var profiles:texture_2d_array<f32>;

// Same angular distribution in the deferred pass and in scattering.
// C0 points right. Positive azimuth turns towards the light's local up.
fn beam(lamp:Lamp,ray:vec3f,filtering:sampler)->f32 {
    if lamp.direction.w < -1. && lamp.right.w < 0. {return 1.;}
    let z=dot(ray,lamp.direction.xyz);
    var scale=1.;
    if lamp.direction.w>=-1. {
        let edge=lamp.direction.w;
        scale=smoothstep(edge,mix(edge,1.,0.36),z);
    }
    if lamp.right.w<0. || scale==0. {return scale;}
    let x=dot(ray,lamp.right.xyz);
    let y=dot(ray,cross(lamp.right.xyz,lamp.direction.xyz));
    let phi=atan2(y,select(x,1.,x*x+y*y<1e-12));
    let polar=atan2(sqrt(max(1e-16,x*x+y*y)),z);
    let uv=vec2f(polar*0.318309886,fract(phi*0.159154943));
    let size=vec2f(textureDimensions(profiles));
    return scale*textureSampleLevel(profiles,filtering,(uv*(size-1.)+0.5)/size,i32(lamp.right.w),0.).r;
}
@group(0) @binding(0) var<uniform> frame: Frame;

// Point lights keep all six faces or none. Neighboring faces overlap by
// four texels so a bilinear PCF footprint never wraps into a different lamp.
fn major_face(ray:vec3f)->u32 {
    let a=abs(ray);
    if a.x>=a.y && a.x>=a.z {return select(1u,0u,ray.x>=0.);}
    if a.y>=a.z {return select(3u,2u,ray.y>=0.);}
    return select(5u,4u,ray.z>=0.);
}
fn lamp_visibility(lamp:Lamp,p:vec3f,n:vec3f,l:vec3f,dist:f32,atlas:texture_depth_2d_array,test:sampler_comparison,medium:bool)->f32 {
    if lamp.shadow.x<0. || dist<lamp.shadow.z {return 1.;}
    var i=u32(lamp.shadow.x);
    if lamp.direction.w < -1. {i+=major_face(-l);}
    let tile=frame.tiles[i];
    let pixel=dist*lamp.shadow.y;
    let bias=n*sign(dot(n,l))*(0.42+1.18*(1.-abs(dot(n,l))))+l*0.38;
    let clip=frame.lamps[i]*vec4f(p+pixel*select(bias,l*0.16,medium),1.);
    if clip.w<=lamp.shadow.z || clip.z<0. {return 1.;}
    let q=clip.xyz/clip.w;
    let margin=tile.w*1.82;
    let uv=tile.xy+clamp((q.xy*vec2f(0.5,-0.5)+0.5)*tile.z,vec2f(margin),vec2f(tile.z-margin));
    if medium || frame.counts.y<2u {
        return textureSampleCompareLevel(atlas,test,uv,3,q.z);
    }
    let a=vec2f(0.73,0.29)*tile.w;
    let b=vec2f(-a.y,a.x);
    return 0.25*(
        textureSampleCompareLevel(atlas,test,uv+a,3,q.z)+textureSampleCompareLevel(atlas,test,uv-a,3,q.z)+
        textureSampleCompareLevel(atlas,test,uv+b,3,q.z)+textureSampleCompareLevel(atlas,test,uv-b,3,q.z));
}

@group(0) @binding(1) var<storage, read> objects: array<Object>;
@group(0) @binding(2) var<storage, read> joints: array<mat4x4f>;
// Sorted bitsets keep the same floating point addition order as a
// direct traversal. The two depth masks span a volume sample. Wider
// segments keep every depth along that ray, never just its midpoint.
struct LightTable {
    lamps: array<Lamp,1024>,
    bins: array<u32>,
}
@group(0) @binding(3) var<storage, read> lights: LightTable;
struct LightList {
    tile: u32,
    first: u32,
    last: u32,
    groups: u32,
    offset: u32,
    remaining: u32,
}
fn bin_mask(list:LightList,k:u32)->u32 {
    let screen = lights.bins[list.tile+k];
    if list.first==list.last {return screen & lights.bins[list.first+k];}
    if list.last>list.first+frame.cluster.z {return screen;}
    return screen & (lights.bins[list.first+k] | lights.bins[list.last+k]);
}
fn light_list(uv:vec2f,span:vec2f)->LightList {
    let size=frame.cluster;
    var list=LightList();
    if size.z>0u {
        let cell=min(vec2u(max(uv,vec2f(0.))*vec2f(size.xy)),size.xy-1u);
        let depth=min(vec2u(log2(max(vec2f(0.),span)+1.)*8.),vec2u(size.w-1u));
        list.tile=(cell.x+cell.y*size.x)*size.z;
        list.first=(size.x*size.y+depth.x)*size.z;
        list.last=(size.x*size.y+depth.y)*size.z;
        list.groups=bin_mask(list,0u);
    }
    return list;
}
fn next_light(list:ptr<function,LightList>)->u32 {
    if frame.cluster.z==0u {
        let i=(*list).offset;
        (*list).offset=i+1u;
        return i;
    }
    while (*list).remaining==0u {
        let groups=(*list).groups;
        if groups==0u {return frame.counts.x;}
        (*list).groups=groups & (groups-1u);
        let group=firstTrailingBit(groups);
        (*list).offset=32u*group;
        (*list).remaining=bin_mask(*list,group+1u);
    }
    let members=(*list).remaining;
    (*list).remaining=members & (members-1u);
    return (*list).offset+firstTrailingBit(members);
}
@group(0) @binding(4) var<storage, read> visible_indices: array<u32>;
struct LightSample{
    position: vec4f,
    sh: array<vec4f,4>,
    positive: vec4f,
    negative: vec4f,
}
@group(0) @binding(5) var<storage, read> probes: array<LightSample>;

// The G-buffer points to the exact drawn instance. Zero is reserved for
// an empty pixel. Keep the upper byte for transmission and unlit flags.
fn entity_at(bits:u32)->u32{
    let entry=bits&0xffffffu;
    if entry==0u{return 0u;}
    return objects[entry-1u].flags.x;
}
// Non-emissive thin surfaces store a filter in the negative half of the
// existing lighting attachment. Terrain uses negative red only. The bias is
// the smallest normal half float and keeps black filters distinguishable.
const FILTER_BIAS=0.00006103515625;
// Only pixels that both emit and transmit need a joint code. Each channel
// has exactly 30*1024 normal, finite half floats. Divide those into 128
// square-root filter levels times 240 logarithmic HDR emission levels.
// (+,-,-) identifies this case. No extra G-buffer bandwidth is needed.
fn store_sheet(c:vec3f, emission:vec3f)->vec3f {
    if all(emission<=vec3f(0.)) {return -c-vec3f(FILTER_BIAS);}
    let pigment=round(sqrt(saturate(c))*127.);
    let energy=round(log2(1.+min(vec3f(65504.),max(emission,vec3f(0.)))*64.)*(239./22.));
    let code=vec3u(pigment*240.+energy)+vec3u(1024u);
    // Rebase the exponent from 15 to 127 and align ten mantissa bits.
    let f=bitcast<vec3f>((code<<vec3u(13u))+vec3u(112u<<23u));
    return f*vec3f(1.,-1.,-1.);
}
fn sheet_code(light:vec3f)->vec3u{
    return (bitcast<vec3u>(abs(light))>>vec3u(13u))-vec3u(113u<<10u);
}
fn sheet_color(light:vec3f)->vec3f {
    if light.x>0. {
        let c=vec3f(sheet_code(light)/240u)/127.;
        return c*c;
    }
    return max(-light-vec3f(FILTER_BIAS),vec3f(0.));
}
fn emitted(light:vec3f)->vec3f {
    if light.g<0. && light.x>0. {
        return (exp2(vec3f(sheet_code(light)%240u)*(22./239.))-1.)/64.;
    }
    return max(light,vec3f(0.));
}
fn sun_cavity(light:vec3f)->f32 {
    return select(1.+clamp(light.r,-1.,0.),1.,light.g<0.);
}
fn sheet_factor(packed:u32)->vec3f{
    let c=unpack4x8unorm(packed).rgb;
    return c*c;
}
const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;
fn sq(x:f32)->f32 {return x*x;}
fn pow5(x:f32)->f32 {let y=x*x;return y*y*x;}
fn luma(v:vec3f)->f32 {return dot(v,vec3f(0.2126,0.7152,0.0722));}
fn safe_unit(x:vec3f)->vec3f {return x*inverseSqrt(max(dot(x,x),1.e-12));}
fn hash12(p:vec2f)->f32 {
    var p3=fract(vec3f(p.xyx)*0.1031);
    p3+=dot(p3,p3.yzx+33.33);
    return fract((p3.x+p3.y)*p3.z);
}
fn noise(p:vec2f)->f32 {
    let i=floor(p);
    let a=fract(p);
    let f=a*a*(3.-2.*a);
    return mix(mix(hash12(i),hash12(i+vec2f(1,0)),f.x),
               mix(hash12(i+vec2f(0,1)),hash12(i+vec2f(1,1)),f.x),f.y);
}
fn reconstruct(uv:vec2f,z:f32)->vec3f {
    let p=frame.inv_vp*vec4f(uv*vec2f(2.,-2.)+vec2f(-1.,1.),z,1.);
    return p.xyz/p.w;
}
fn projected(p:vec3f)->vec3f {
    let clip=frame.vp*vec4f(p,1.);
    let q=clip.xyz/clip.w;
    return vec3f(q.xy*vec2f(0.5,-0.5)+0.5,q.z);
}
struct Screen {
    @builtin(position) pixel:vec4f,
    @location(0) uv:vec2f,
}
@vertex fn screen_vs(@builtin(vertex_index) i:u32)->Screen {
    let uv=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return Screen(vec4f(uv*vec2f(2.,-2.)+vec2f(-1.,1.),0.,1.),uv);
}

// Local light captures. The surface-to-box ray end anchors reflections in
// world space. Adjacent boxes crossfade, with the sky beyond the last box.
struct ReflectionBox { center:vec4f, extent:vec4f }
struct ReflectionData { dims:vec4u, boxes:array<ReflectionBox,8> }
@group(3) @binding(0) var<uniform> captures:ReflectionData;
@group(3) @binding(1) var local_env:texture_cube_array<f32>;
@group(3) @binding(2) var local_filter:sampler;
@group(3) @binding(3) var panorama:texture_2d<f32>;
@group(3) @binding(4) var air_grid:texture_3d<f32>;

fn air_coordinate(uv:vec2f,distance_z:f32,size:vec3f)->vec3f{
    let edge=vec2f(0.5)/size.xy;
    let screen=clamp(uv-frame.temporal.xy,edge,vec2f(1.)-edge);
    let z=sqrt(clamp(distance_z/frame.air.x,0.,1.));
    return vec3f(screen,(z*(size.z-1.)+0.5)/size.z);
}
fn integrated_air(uv:vec2f,p:vec3f)->vec4f{
    let distance_z=-(frame.view*vec4f(p,1.)).z;
    let coord=air_coordinate(uv,distance_z,vec3f(textureDimensions(air_grid)));
    return textureSampleLevel(air_grid,local_filter,coord,0.);
}
fn local_radiance(p:vec3f,ray:vec3f,rough:f32,fallback:vec3f)->vec3f {
    if captures.dims.x==0u {return fallback;}
    let inv=1./max(abs(ray),vec3f(1.e-6));
    let side=select(vec3f(-1.),vec3f(1.),ray>=vec3f(0.));
    var value=vec3f(0.);
    var weight=0.;
    for(var i=0u;i<captures.dims.x;i++){
        let b=captures.boxes[i];
        let local=p-b.center.xyz;
        let left=b.extent.xyz-abs(local);
        let edge=min(left.x,min(left.y,left.z));
        if edge<=0. || b.center.w<=0. {continue;}
        let crossfade=smoothstep(0.,b.extent.w,edge);
        let distance=(b.extent.xyz-side*local)*inv;
        let corrected=local+ray*min(distance.x,min(distance.y,distance.z));
        let dir=mix(safe_unit(corrected),ray,rough*rough);
        let result=textureSampleLevel(local_env,local_filter,dir,i32(i),f32(captures.dims.y)*rough);
        value+=result.rgb*(crossfade*b.center.w);
        weight+=crossfade;
    }
    return value/max(weight,1.)+fallback*max(1.-weight,0.);
}

fn rotate_sky(d:vec3f)->vec3f {
    return vec3f(d.x*frame.sky.x-d.z*frame.sky.y,d.y,d.z*frame.sky.x+d.x*frame.sky.y);
}

// GGX reflects a broad range of directions. The peak moves away from
// the mirror ray towards the normal as the slope distribution broadens.
fn specular_direction(n:vec3f,v:vec3f,rough:f32)->vec3f{
    let alpha=rough*rough;
    let smoothness=1.-alpha;
    let mirror=smoothness*(alpha+sqrt(smoothness));
    return safe_unit(mix(n,reflect(-v,n),mirror));
}
fn sky_mip(rough:f32)->f32{
    return pow(max(rough,0.),2./3.)*frame.sky.w;
}
fn filtered_radiance(env:vec4f)->vec3f{
    return (env.rgb+frame.ground.rgb*(1.-env.a))*frame.sky.z;
}

// Order-two real spherical harmonics with cosine convolution folded into the coefficients.
fn irradiance(n:vec3f)->vec3f {
    let a=rotate_sky(n);
    var total=frame.sh[0].rgb*0.282095;
    total+=0.488603*(a.y*frame.sh[1].rgb+a.z*frame.sh[2].rgb+a.x*frame.sh[3].rgb);
    total+=1.092548*(a.x*a.y*frame.sh[4].rgb+a.y*a.z*frame.sh[5].rgb+a.x*a.z*frame.sh[7].rgb);
    total+=0.315392*(3.*a.z*a.z-1.)*frame.sh[6].rgb+0.546274*(a.x*a.x-a.y*a.y)*frame.sh[8].rgb;
    return mix(frame.ground.xyz,max(total,vec3f(0.02)),smoothstep(-1.,0.5,n.y));
}


fn transmittance(origin:vec3f,p:vec3f)->f32 {
    let delta=p-origin;
    let height=frame.ground.w;
    let a=height*(max(origin.y-frame.water.y,0.));
    let b=height*(max(p.y-frame.water.y,0.));
    var integral=exp(-a);
    if abs(a-b)>0.005 {integral=(exp(-a)-exp(-b))/(b-a);}
    return exp(-frame.fog.w*max(0.,length(delta)-frame.atmosphere.x)*integral);
}
