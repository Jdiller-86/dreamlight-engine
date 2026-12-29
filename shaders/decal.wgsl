// A projector writes material attributes between opaque visibility and
// lighting. The three sources are immutable copies of its receiver pixels.
@group(1) @binding(0) var pigment_map:texture_2d_array<f32>;
@group(1) @binding(1) var detail_map:texture_2d_array<f32>;
@group(1) @binding(2) var property_map:texture_2d_array<f32>;
@group(1) @binding(4) var project_sampler:sampler;
@group(2) @binding(0) var old_color:texture_2d<f32>;
@group(2) @binding(1) var old_normal:texture_2d<f32>;
@group(2) @binding(2) var old_extra:texture_2d<f32>;
@group(2) @binding(3) var receiver_id:texture_2d<u32>;
@group(2) @binding(4) var receiver_depth:texture_depth_2d;
struct Projector{
    u:vec4f, h:vec4f, v:vec4f, tint:vec4f,
    edge:vec4f, material:vec4f, pattern:vec4f, flags:vec4u,
}
@group(3) @binding(0) var<storage,read> projectors:array<Projector>;
@group(3) @binding(1) var<storage,read> references:array<u32>;
struct Tile{
    @builtin(position) pos:vec4f,
    @location(0) @interpolate(flat) span:vec2u,
}
@vertex fn stamp_vs(@location(0) bounds:vec4f,@location(1) span:vec2u,@builtin(vertex_index) i:u32)->Tile{
    let corner=array<vec2f,6>(vec2f(0.,0.),vec2f(1.,0.),vec2f(0.,1.),vec2f(0.,1.),vec2f(1.,0.),vec2f(1.,1.))[i];
    let p=mix(bounds.xy,bounds.zw,corner)*frame.resolution.zw;
    let pos=vec4f(p*vec2f(2.,-2.)+vec2f(-1.,1.),0.,1.);
    return Tile(pos,span);
}
struct Coating{
    @location(0) color:vec4f,
    @location(1) normal:vec4f,
    @location(2) extra:vec4f,
}
// Never differentiate across a foreground silhouette. Take the shorter
// one-sided difference, including at the boundaries of the viewport.
fn neighbor(id:vec2i,step:vec2i,z:f32,p:vec3f)->vec3f{
    let max_id=vec2i(frame.resolution.xy)-1;
    let l=id-step;
    let r=id+step;
    let zl=textureLoad(receiver_depth,clamp(l,vec2i(0),max_id),0);
    let zr=textureLoad(receiver_depth,clamp(r,vec2i(0),max_id),0);
    let right=any(l<vec2i(0)) || (all(r<=max_id) && abs(zr-z)<=abs(zl-z));
    let xy=vec2f(select(l,r,right))+0.5;
    let q=reconstruct(xy*frame.resolution.zw,select(zl,zr,right));
    return select(p-q,q-p,right);
}
fn worn(p:vec2f,footprint:f32)->f32{
    var sum=0.;
    var q=p;
    var w=0.49;
    for(var i=0;i<5;i++){
        let f=1.-smoothstep(0.32,1.,footprint*exp2(f32(i)));
        sum+=w*(noise(q)-0.5)*f;
        q=mat2x2f(1.66,1.18,-1.18,1.66)*q+vec2f(11.7,0.33);
        w*=0.61;
    }
    return sum;
}
@fragment fn stamp_fs(tile:Tile)->Coating{
    let id=vec2i(tile.pos.xy);
    let z=textureLoad(receiver_depth,id,0);
    if z>=1.{discard;}
    let bits=textureLoad(receiver_id,id,0).r;
    let obj=entity_at(bits);
    let p=reconstruct(tile.pos.xy*frame.resolution.zw,z);
    var out=Coating(textureLoad(old_color,id,0),textureLoad(old_normal,id,0),textureLoad(old_extra,id,0));
    let dx=neighbor(id,vec2i(1,0),z,p);
    let dy=neighbor(id,vec2i(0,1),z,p);
    // Scale each derivative before crossing. At close range pixels
    // can cover less than one square millimetre.
    let plane=safe_unit(cross(safe_unit(dy),safe_unit(dx)));
    var touched=false;
    for(var i=tile.span.x;i<tile.span.y;i++){
        let s=projectors[references[i]];
        let receiver=s.flags.x;
        if (receiver==1u && obj!=0u) || (receiver==2u && obj==0u) ||
           (receiver==3u && (obj==0u || obj!=s.flags.y)){continue;}
        let local=vec3f(dot(s.u,vec4f(p,1.)),dot(s.h,vec4f(p,1.)),dot(s.v,vec4f(p,1.)));
        if any(abs(local)>vec3f(0.5)){continue;}
        let color=out.color;
        let nr=out.normal;
        let old=out.extra;
        let n=safe_unit(nr.xyz);
        let facing=dot(plane,safe_unit(s.h.xyz));
        let side=smoothstep(s.edge.z,s.edge.w,facing);
        if side<=0.{continue;}
        let tx=vec2f(dot(s.u.xyz,dx),dot(s.v.xyz,dx));
        let ty=vec2f(dot(s.u.xyz,dy),dot(s.v.xyz,dy));
        let uv=local.xz+0.5;
        let tex=uv*s.pattern.xy;
        let gx=tx*s.pattern.xy;
        let gy=ty*s.pattern.xy;
        let slice=i32(s.flags.w>>8u);
        let pigment=textureSampleGrad(pigment_map,project_sampler,tex,slice,gx,gy);
        let extent=2.*abs(local.xz);
        let shape=s.flags.z&3u;
        let boundary=max(extent.x,extent.y);
        var rim=select(boundary,length(extent),shape>0u);
        let foot=max(length(tx),length(ty));
        let seed=s.pattern.zw;
        var aged=1.;
        if shape==2u || s.edge.y>0. {
            let variation=worn(uv*5.7+seed,foot*5.7);
            if shape==2u{rim+=variation*0.94+0.16;}
            if s.edge.y>0. {
                let chips=worn(uv*35.+seed,foot*35.);
                let mask=variation*0.38+chips*0.62;
                aged=1.-smoothstep(0.28-s.edge.y*0.72,0.47-s.edge.y*0.72,mask);
            }
        }
        let fringe=max(0.0005,min(0.5,2.*foot));
        let fade=1.-smoothstep(1.-max(s.edge.x,fringe),1.,max(rim,boundary));
        let depth_fade=1.-smoothstep(0.39,0.5,abs(local.y));
        let film=side*fade*aged*depth_fade;
        if film<=0.001{continue;}
        var properties=vec3f(1.,nr.w,color.a);
        var height=0.5;
        if (s.flags.w&14u)!=0u{
            let packed=textureSampleGrad(property_map,project_sampler,tex,slice,gx,gy);
            if (s.flags.w&2u)!=0u{properties=vec3f(1.,packed.gb);}
            if (s.flags.w&4u)!=0u{properties.x=packed.r;}
            if (s.flags.w&8u)!=0u{height=packed.a;}
        }
        // Shift the blend threshold using both the cavities of the base
        // surface and the height of the incoming grain. Keep artist alpha.
        let settle=s.material.w;
        let cavity=clamp(1.-old.a + 0.42*(1.-dot(plane,n)),0.,1.);
        let bias=(cavity-0.22)*settle + (height-0.52)*abs(settle);
        let deposits=smoothstep(0.30,0.86,film*0.72+bias);
        let coat=mix(film,deposits*smoothstep(0.,0.45,film),abs(settle));
        let alpha=pigment.a*s.tint.a*coat;
        if alpha<=0.001{continue;}
        let blend=s.flags.z>>2u;
        var ink=pigment.rgb*s.tint.rgb;
        if blend==1u{ink*=color.rgb;}
        if blend==2u{ink=color.rgb;}
        var normal=n;
        if (s.flags.w&1u)!=0u && s.material.x>0. {
            // Apply the tangent slope of the coating to the receiver. A neutral
            // texture leaves the actual normal of the receiver unchanged.
            let b=textureSampleGrad(detail_map,project_sampler,tex,slice,gx,gy).xyz*2.-1.;
            let q=safe_unit(s.u.xyz)*b.x-safe_unit(s.v.xyz)*b.y;
            let slope=q-n*dot(q,n);
            normal=safe_unit(n+slope*(s.material.x*alpha/max(0.25,b.z)));
        }
        if s.material.y>=0.{properties.y=s.material.y;}
        if s.material.z>=0.{properties.z=s.material.z;}
        var extra=vec4f(old.rgb,old.a*mix(1.,properties.x,alpha));
        if frame.modes.x==26u{
            // The diagnostic stores the final visible projector separately
            // from the receiver ID. Binary16 represents 0..2047 exactly.
            let code=references[i]+1u;
            let layer=(blend<<9u)|u32(round(alpha*511.));
            extra=vec4f(f32(code&2047u),f32(code>>11u),f32(layer),extra.w);
        }
        out=Coating(mix(color,vec4f(ink,properties.z),alpha),
            vec4f(normal,mix(nr.a,clamp(properties.y,0.045,1.),alpha)),extra);
        touched=true;
    }
    if !touched{discard;}
    return out;
}
