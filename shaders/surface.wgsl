// The surface compiler appends evaluate(uv) using only engine operations.
// Both noise families wrap their lattice before hashing. This also keeps
// the gradients continuous where neighboring tiles meet.
struct Fields {
    color:vec4f,
    armh:vec4f,
}
@group(0) @binding(0) var<storage,read> settings:array<vec4f>;
@group(0) @binding(1) var base:texture_storage_2d<rgba16float,write>;
@group(0) @binding(2) var properties:texture_storage_2d<rgba16float,write>;

fn gray(c:vec3f)->f32{
    return dot(c,vec3f(0.2126,0.7152,0.0722));
}
fn linearize(c:vec3f)->vec3f{
    return select(c/12.92,pow((c+0.055)/1.055,vec3f(2.4)),c>vec3f(0.04045));
}
fn rotate_uv(uv:vec2f,turn:u32)->vec2f{
    return array<vec2f,4>(uv,vec2f(uv.y,1.-uv.x),1.-uv,vec2f(1.-uv.y,uv.x))[turn];
}
fn levels(v:f32,p:vec3f)->f32{
    let span=p.y-p.x;
    if abs(span)<0.00001{return step(p.x,v);}
    return pow(saturate((v-p.x)/span),p.z);
}
fn scramble(h:u32)->u32{
    var v=h;
    v=(v^(v>>16u))*0x7feb352du;
    v=(v^(v>>15u))*0x846ca68bu;
    return v^(v>>16u);
}
fn bitseed(data:vec4f)->u32{
    return u32(data.x)|(u32(data.y)<<16u);
}
fn site(ij:vec2i,period:vec2i,key:u32)->u32{
    let p=vec2u((ij+period*2)%period);
    return scramble(p.x*0x3e2dc757u ^ p.y*0xc2b2ae35u ^ key);
}
fn uniform01(h:u32)->f32{return f32(h>>8u)*(1./16777216.);}
fn field(uv:vec2f,period:vec2i,key:u32)->f32{
    let p=fract(uv)*vec2f(period);
    let ij=vec2i(floor(p));
    let f=fract(p);
    let w=f*f*f*(f*(f*6.-15.)+10.);
    return mix(mix(uniform01(site(ij,period,key)),uniform01(site(ij+vec2i(1,0),period,key)),w.x),
               mix(uniform01(site(ij+vec2i(0,1),period,key)),uniform01(site(ij+vec2i(1),period,key)),w.x),w.y);
}
fn fbm(uv:vec2f,p:vec4f,q:vec4f)->f32{
    let seed=bitseed(q);
    var scale=vec2i(p.xy);
    var sum=0.;
    var w=1.;
    var mass=0.;
    var uv0=uv;
    for(var i=0u;i<u32(p.z);i++) {
        let v=field(uv0,scale,seed+0x9e3779b9u*i);
        sum+=w*mix(v,1.-abs(2.*v-1.),q.z);
        mass+=w;
        w*=p.w;
        scale*=vec2i(2);
        uv0=fract(uv0+vec2f(0.394351,0.110123));
    }
    return sum/max(mass,0.00001);
}
fn cellular(uv:vec2f,p:vec4f,q:vec4f)->f32{
    let period=vec2i(p.xy);
    let pos=fract(uv)*p.xy;
    let ij=vec2i(floor(pos));
    let center=fract(pos)-0.5;
    let seed=bitseed(q);
    var d=9.;
    var d2=9.;
    var color=0.;
    // A second ring catches a closer neighbor across a jittered cell.
    for(var j=-2;j<=2;j++){
        for(var i=-2;i<=2;i++){
            let k=vec2i(i,j);
            let h=site(ij+k,period,seed);
            let r=(vec2f(uniform01(h),uniform01(scramble(h^0x840d5f39u)))-0.5)*p.z;
            let delta=vec2f(k)+r-center;
            let ds=dot(delta,delta);
            if ds<d{
                color=uniform01(scramble(h^0xedae811du));
                d2=d;d=ds;
            }else{d2=min(d2,ds);}
        }
    }
    let dist=sqrt(d);
    let border=sqrt(d2)-dist;
    switch u32(p.w){
        case 0u:{return color;}
        case 1u:{return 1.-saturate(2.2*border);}
        case 2u:{return saturate(dist);}
        default:{
            let pebble=smoothstep(0.013,0.21,border)*sqrt(saturate(1.-d*2.83));
            return pebble*(0.38+0.62*color);
        }
    }
}
@compute @workgroup_size(8,8)
fn build(@builtin(global_invocation_id) gid:vec3u){
    let size=textureDimensions(base);
    let id=gid.xy+vec2u(0u,u32(settings[0].z));
    if any(id>=size){return;}
    let uv=(vec2f(id)+0.5)/vec2f(size);
    let v=evaluate(uv);
    textureStore(base,id,saturate(v.color));
    textureStore(properties,id,saturate(v.armh));
}
