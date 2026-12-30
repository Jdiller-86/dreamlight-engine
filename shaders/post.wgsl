// Hierarchical colour processing. Source is rebound to the preceding pass.
fn trace(origin:vec3f,dir:vec3f,initial:f32)->vec4f {
    var t=initial;
    var previous=0.;
    let steps=select(32,20,frame.counts.y<=1u);
    for(var i=0;i<steps;i++){
        let q=origin+t*dir;
        let proj=projected(q);
        if any(proj.xy<=vec2f(0.)) || any(proj.xy>=vec2f(1.)) || proj.z<=0. || proj.z>=1. {break;}
        let uv=proj.xy;
        let z=depth_at(uv);
        if proj.z>=z {
            let p=point_at(uv);
            if distance(p,q)<0.32+t*0.45 {
                var lo=previous;
                var hi=t;
                for(var j=0;j<5;j++){
                    let k=(hi+lo)*0.5;
                    let mid=projected(origin+dir*k);
                    if mid.z>depth_at(mid.xy){hi=k;}else{lo=k;}
                }
                let hit=projected(origin+dir*hi).xy;
                let edge=min(hit,1.-hit);
                let visibility=smoothstep(0.,0.066,min(edge.x,edge.y));
                return vec4f(fetch(hit),visibility);
            }
        }
        previous=t;
        t=t*1.17+0.055;
    }
    return vec4f(0.);
}
fn ripples(p:vec2f,t:f32)->f32 {
    let a=vec2f(p.x+0.6*p.y,p.y-0.6*p.x);
    let b=vec2f(p.x-0.37*p.y,p.y+0.37*p.x);
    return noise(a*vec2f(1.8,4.7)+vec2f(t*0.42,-t*0.12))
        +0.44*noise(b*vec2f(6.1,15.5)-vec2f(t*0.81,t*0.16))
        +0.12*noise(a*vec2f(17.,34.)+vec2f(0.,1.24*t));
}
// Short wave packets with analytic slopes. Each impact has a stable
// world position and time, so they do not follow the camera.
fn rain_rings(p:vec2f,t:f32,range:f32)->vec2f {
    let strength=frame.weather.z*(1.-smoothstep(5.,19.,range));
    if strength<=0. {return vec2f(0.);}
    let q=p*3.46;
    let grid=floor(q);
    var slope=vec2f(0.);
    for(var z=-1;z<=1;z++){
        for(var x=-1;x<=1;x++){
            let cell=grid+vec2f(f32(x),f32(z));
            let clock=t*1.57+hash12(cell+0.716);
            let age=fract(clock);
            let key=cell+floor(clock)*vec2f(5.71,32.82);
            if hash12(key*0.793)>strength {continue;}
            let center=cell+vec2f(hash12(key),hash12(key+23.9));
            let offset=q-center;
            let d=max(0.001,length(offset));
            let gap=d-0.72*age;
            let wave=sin(gap*58.)*exp(-92.*gap*gap);
            slope+=offset/d*(wave*(1.-age)*smoothstep(0.,0.081,age));
        }
    }
    return slope*(0.123*strength);
}

// The shallow-water wave speed comes from the local depth under the
// contact. Evaluate the packet analytically to allow reverse scrubbing.
fn contact_waves(p:vec3f)->vec2f {
    var slope=vec2f(0.);
    for(var i=0u;i<u32(frame.contact.w);i++){
        let touch=frame.ripples[2u*i];
        if abs(p.y-touch.y)>0.001 {continue;}
        let shape=frame.ripples[2u*i+1u];
        let offset=p.xz-touch.xz;
        let age=touch.w;
        let radius=length(offset);
        let front=shape.z*age+0.15*shape.y;
        let travel=radius-front;
        let width=max(0.034,0.39*shape.y)+0.075*age;
        let gap=travel/width;
        if gap>2. || gap< -3. {continue;}
        let strength=(1.-smoothstep(0.1,shape.w,age))*shape.x*0.25/(1.+2.2*front);
        let body=sin(5.9*gap)*exp(-1.27*gap*gap);
        let tail=sin(8.7*gap+0.6)*exp(-1.45*sq(gap+1.24));
        slope+=offset/max(0.008,radius)*(body+0.45*tail)*strength;
    }
    return slope;
}

struct PoolRaster {
    @builtin(position) pixel:vec4f,
    @location(0) world:vec3f,
}
@vertex fn pool_vs(@location(0) origin:vec3f,@location(1) shape:vec3f,@builtin(vertex_index) i:u32)->PoolRaster {
    let corners=array<vec2f,6>(vec2f(0,0),vec2f(0,1),vec2f(1,0),vec2f(1,1),vec2f(1,0),vec2f(0,1));
    var uv=corners[i];
    if (shape.z==1. && i>=3u)||(shape.z==2. && i<3u){uv=vec2f(0.);}
    let p=origin+vec3f(uv.x*shape.x,0.,uv.y*shape.y);
    return PoolRaster(frame.vp*vec4f(p,1.),p);
}

@fragment fn pool_fs(s:PoolRaster)->@location(0) vec4f {
    let uv=s.pixel.xy*frame.resolution.zw;
    let p=s.world;
    let ray=p-frame.eye.xyz;
    let d=length(ray);
    let view=-ray/max(0.0001,d);
    let bed=point_at(uv);
    let column=p.y-bed.y;
    // Test the displaced opaque surface, including stones and roots. The
    // global water plane, if present, takes priority over submerged pools.
    if view.y<=0. || column<=0. || s.pixel.z>=depth_at(uv) ||
        (frame.water.x>0. && frame.water.y>=p.y && frame.modes.x==0u){discard;}
    if frame.modes.x==22u {
        let depth=smoothstep(0.,1.,log2(1.+column*95.)/5.);
        return vec4f(mix(vec3f(0.117,0.92,0.9),vec3f(0.034,0.16,0.85),depth),1.);
    }
    let time=frame.eye.w;
    let e=max(0.006,d*0.0012);
    let h=ripples(p.xz,time);
    let dx=h-ripples(p.xz+vec2f(e,0.),time);
    let dz=h-ripples(p.xz+vec2f(0.,e),time);
    let wind=(0.0012+0.0093*smoothstep(0.004,0.25,column))*frame.water.z*frame.weather.x;
    let slope=vec2f(dx,dz)*(wind/e)+rain_rings(p.xz,time,d)+contact_waves(p);
    let n=safe_unit(vec3f(slope.x,1.,slope.y));
    let dir=reflect(-view,n);
    let fog=transmittance(frame.eye.xyz,p);
    let thickness=clamp(column/max(0.061,view.y),0.,15.);
    let vis=sun_filter(p,n,choose_cascade(p),true);
    let shift=uv+slope*min(0.1,0.12*thickness);
    let behind=select(uv,shift,point_at(shift).y<p.y);
    let trans=exp(-vec3f(2.8,2.19,1.83)*thickness);
    let tint=frame.water_color.rgb*(0.35+0.081*vis*frame.sun.w);
    let body=mix(tint,fetch(behind)*vec3f(0.79,0.78,0.76),trans);
    let horizon=radiance(dir,sky_mip(0.152))*frame.sun_color.w;
    var reflected=mix(frame.fog.rgb*frame.sun_color.w,local_radiance(p,dir,0.078,horizon),fog);
    if frame.counts.y>0u && d<72. {
        let hit=trace(p+n*0.009,dir,0.06);
        reflected=mix(reflected,hit.rgb,hit.a);
    }
    let fresnel=(0.0204+0.9796*pow5(1.-clamp(dot(n,view),0.,1.)))*frame.water.w;
    let sun=pow(max(0.,dot(dir,frame.sun.xyz)),950.)*frame.sun.w*vis*6.5;
    let value=mix(body,reflected,min(1.,fresnel))+sun*frame.sun_color.rgb*fog;
    return vec4f(mix(fetch(uv),value,smoothstep(0.,0.0016,column)),1.);
}

fn water_surface(p:vec3f,v:vec3f,d:f32,scene_p:vec3f,uv:vec2f)->vec3f {
    let time=frame.eye.w*(0.6+0.6*frame.weather.x);
    let epsilon=max(0.012,d*0.001);
    let h=ripples(p.xz,time);
    let dx=h-ripples(p.xz+vec2f(epsilon,0.),time);
    let dz=h-ripples(p.xz+vec2f(0.,epsilon),time);
    let strength=frame.water.z*(1.+frame.weather.z)*0.021/epsilon;
    let slope=vec2f(dx,dz)*strength+rain_rings(p.xz,frame.eye.w,d)+contact_waves(p);
    let n=normalize(vec3f(slope.x,1.,slope.y));
    let thick=max(0.,length(frame.eye.xyz-scene_p)-d);
    let sun_vis=sun_filter(p,n,choose_cascade(p),true);
    let reflection=reflect(-v,n);
    let hit=trace(p+vec3f(0.,0.028,0.),reflection,0.14);
    let sky=radiance(reflection,sky_mip(0.258))*frame.sun_color.w*0.68;
    let reflected=mix(sky,hit.rgb,hit.a);
    let refracted=uv+n.xz*min(0.18,thick*0.053);
    let behind=select(uv,refracted,point_at(refracted).y<frame.water.y);
    let thru=exp(-vec3f(0.97,0.51,0.37)*thick);
    let tint=frame.water_color.rgb*(0.31+0.11*sun_vis*frame.sun.w);
    let body=mix(tint,fetch(behind),thru);
    let fresnel=(0.027+0.973*pow5(1.-max(0.,dot(n,v))))*frame.water.w;
    let highlight=pow(max(0.,dot(reflection,frame.sun.xyz)),540.)*frame.sun.w*frame.sun_color.rgb*sun_vis*7.;
    let foam=(1.-smoothstep(0.,0.13,thick))*smoothstep(0.72,0.98,h)*noise(p.xz*32.)*0.56;
    let surface=mix(body,reflected,min(1.,fresnel))+highlight+foam*vec3f(0.25,0.29,0.27);
    if frame.air.x>0. {
        let air=integrated_air(uv,p);
        return surface*air.a+air.rgb;
    }
    return mix(frame.fog.rgb*frame.sun_color.w,surface,transmittance(frame.eye.xyz,p));
}
@fragment fn surface_fs(s:Screen)->@location(0) vec4f {
    let uv=s.uv;
    var color=fetch(uv);
    if frame.modes.x!=0u {return vec4f(color,1.);}
    let p=point_at(uv);
    let eye=frame.eye.xyz;
    let dir=safe_unit(p-eye);
    let water_dist=(frame.water.y-eye.y)/min(-0.000001,dir.y);
    if frame.water.x>0. && dir.y<0. && water_dist>0. && water_dist<distance(p,eye) {
        color=water_surface(eye+dir*water_dist,-dir,water_dist,p,uv);
    }else if frame.water.w>0. && frame.counts.y>0u {
        let nr=textureLoad(g_normal,pixel(uv),0);
        if nr.a>0. && nr.a<0.39 {
            let n=safe_unit(nr.xyz);
            let reflection=specular_direction(n,-dir,nr.a);
            let hit=trace(p+n*0.035,reflection,0.12);
            let base=textureLoad(g_color,pixel(uv),0);
            let f0=mix(vec3f(0.04),base.rgb,base.a);
            let strength=environment_brdf(f0,max(0.,dot(n,-dir)),nr.a)*frame.water.w;
            let sky=radiance(reflection,sky_mip(nr.a))*frame.sun_color.w;
            color=max(vec3f(0.),color+(hit.rgb-sky)*strength*(hit.a*(1.-smoothstep(0.18,0.39,nr.a))));
        }
    }
    if frame.water.x>0. && eye.y<frame.water.y {
        color=mix(frame.water_color.rgb,color*vec3f(0.41,0.74,0.78),exp(-distance(p,eye)*0.21));
    }
    return vec4f(color,1.);
}
fn down(uv:vec2f)->vec3f {
    let d=1./vec2f(textureDimensions(source));
    var sum=fetch(uv)*4.;
    sum+=fetch(uv+d)+fetch(uv-d)+fetch(uv+d*vec2f(-1.,1.))+fetch(uv+d*vec2f(1.,-1.));
    return sum*0.125;
}
@fragment fn bright_fs(s:Screen)->@location(0) vec4f {
    let c=down(s.uv)*frame.post.x;
    var meter=1.;
    if frame.grade.z>0.{meter=log2(max(luma(c),1./4096.));}
    return vec4f(c*max(0.,1.-0.90/max(luma(c),0.02)),meter);
}
@fragment fn down_fs(s:Screen)->@location(0) vec4f {return vec4f(down(s.uv),1.);}
fn tent(tex:texture_2d<f32>,uv:vec2f)->vec3f {
    let d=1.35/vec2f(textureDimensions(tex));
    let x=vec2f(d.x,0.);
    let y=vec2f(0.,d.y);
    return (textureSampleLevel(tex,bilinear,uv+x,0.).rgb+textureSampleLevel(tex,bilinear,uv-x,0.).rgb+
        textureSampleLevel(tex,bilinear,uv+y,0.).rgb+textureSampleLevel(tex,bilinear,uv-y,0.).rgb)*0.25;
}
// Preserve ratios until the shoulder. The white compression gently desaturates intense light.
fn tone(x:vec3f)->vec3f {
    if frame.modes.z==2u{return clamp(x,vec3f(0.),vec3f(1.));}
    if frame.modes.z==3u {
        // A soft shadow toe and long highlight shoulder keep textured bark visible
        // and gradually bring high-luminance colors toward the display white.
        let a=pow(max(vec3f(0.),x),vec3f(1.25));
        let film=a/(a+vec3f(0.89));
        let y=max(luma(x),0.00001);
        let lum=pow(y,1.25);
        let ratios=x*lum/((lum+0.89)*y);
        let mapped=mix(film,ratios,0.34/(1.+y));
        return mix(mapped,vec3f(luma(mapped)),0.25*smoothstep(0.8,7.,y));
    }
    let c=max(vec3f(0.),x-0.006);
    let peak=max(max(c.r,c.g),c.b);
    if frame.modes.z==1u {
        if peak<0.76 {return c;}
        let shoulder=1.-0.0576/(peak-0.52);
        return mix(c*(shoulder/peak),vec3f(shoulder),1.-1./(1.+0.15*(peak-shoulder)));
    }
    let film=c*(1.14+c*0.075)/(1.+c*1.20+c*c*0.075);
    let y=luma(c);
    let lum=y*(1.14+y*0.075)/(1.+y*1.2+y*y*0.075);
    let restored=c*(lum/max(0.0001,y));
    return mix(film,restored,0.44/(1.+peak*0.6));
}
fn gamma_encode(c:vec3f)->vec3f {
    let v=max(c,vec3f(0.));
    return select(1.055*pow(v,vec3f(1./2.4))-0.055,12.92*v,v<=vec3f(0.0031308));
}
fn lens_limit()->f32 {return clamp(frame.resolution.y*0.017,5.,24.);}
fn blur_radius(uv:vec2f)->f32 {
    let depth_linear=frame.lens.w/max(0.000001,1.-depth_at(uv));
    let strength=frame.resolution.y*(frame.lens.y/900.);
    return clamp((frame.lens.x/max(0.1,depth_linear)-1.)*strength,-lens_limit(),lens_limit());
}
@fragment fn lens_fs(s:Screen)->@location(0) f32{
    if frame.lens.y<=0. {return 0.;}
    var radius=0.;
    let origin=vec2i(s.pixel.xy)*8;
    // Conservative maxima over eight-pixel tiles. Subsample on low settings.
    let step=select(2,1,frame.counts.y>=2u);
    for(var y=0;y<8;y+=step){
        for(var x=0;x<8;x+=step){
            let uv=(vec2f(origin+vec2i(x,y))+0.5)*frame.resolution.zw;
            radius=max(radius,blur_radius(uv));
        }
    }
    return radius;
}
fn focal_sample(uv:vec2f)->vec3f {
    let center=fetch(uv);
    if frame.lens.y<=0. {return center;}
    let range=lens_limit();
    let coc=blur_radius(uv);
    let pitch=frame.resolution.zw;
    // Grow a near-field footprint into neighboring background pixels. This is
    // what lets a blurred leaf cross a sharp, sunlit edge behind it.
    let tiles=vec2i(textureDimensions(fifth));
    let tile=vec2i(uv*vec2f(tiles));
    var radius=abs(coc);
    let span=select(1,2,range>10.);
    for(var y=-span;y<=span;y++){
        for(var x=-span;x<=span;x++){
            let q=clamp(tile+vec2i(x,y),vec2i(0),tiles-1);
            let r=textureLoad(fifth,q,0).r;
            let delta=((vec2f(q)+0.5)/vec2f(tiles)-uv)*frame.resolution.xy;
            if dot(delta,delta)<sq(r+5.7) {radius=max(radius,r);}
        }
    }
    if radius<0.6{return center;}
    let count=select(select(14,24,frame.counts.y>=2u),36,frame.counts.y>=3u);
    let jitter=frame.temporal.z*2.117+0.31;
    let far_radius=max(0.,-coc);
    var near=vec4f(0.);
    var far=vec4f(0.);
    var hidden=vec4f(0.);
    for(var i=0;i<count;i++){
        let a=2.399963*f32(i)+jitter;
        let ring=radius*sqrt((f32(i)+0.4)/f32(count));
        let coord=uv+vec2f(cos(a),sin(a))*ring*pitch;
        let r=blur_radius(coord);
        let sample=vec4f(fetch(coord),1.);
        if r>0.6 {
            let reaches=1.-smoothstep(r-0.8,r+0.8,ring);
            near+=sample*(reaches*min(5.,sq(radius/max(1.,r))));
        }else{
            let weight=1.-smoothstep(far_radius-0.5,far_radius+0.5,ring);
            far+=sample*weight;
            hidden+=sample;
        }
    }
    let outside=hidden.rgb/max(0.001,hidden.a);
    let background=select(center,outside,coc>0.6 && hidden.a>0.);
    let b=mix(background,(far.rgb+center)/(far.a+1.),smoothstep(0.55,1.38,far_radius));
    let c=near.rgb/max(0.001,near.a);
    let alpha=min(1.,near.a/f32(count));
    let defocus=smoothstep(0.6,1.5,radius);
    return mix(center,mix(b,c,alpha),defocus);
}
@group(3) @binding(5) var grade_table:texture_3d<f32>;
@group(3) @binding(6) var meter_grid:texture_3d<f32>;
fn local_adjustment(uv:vec2f,x:vec3f)->f32{
    let stop=clamp(log2(max(luma(x),1./4096.)),-12.,11.);
    let z=(stop+12.5)/24.;
    let m=textureSampleLevel(meter_grid,bilinear,vec3f(uv,z),0.);
    // Avoid divisions by tiny histogram masses, particularly at the
    // boundary of an intense sub-pixel emissive and a shaded surface.
    let valid=smoothstep(0.001,0.04,m.y);
    let edge_mean=mix(m.z,m.x/max(m.y,0.001),valid);
    let base=mix(m.z,edge_mean,frame.meter.z);
    let delta=log2(0.18)-base;
    let lift=select(frame.meter.y,frame.meter.x,delta>0.);
    let detail=frame.meter.w*clamp(stop-edge_mean,-1.5,1.5);
    // The smooth shoulder caps the EV shift in very dark corners and
    // in the sky without a discontinuity at middle gray.
    return lift*delta*inverseSqrt(13.+delta*delta)+valid*detail;
}
fn exposure_display(offset:f32,lit:vec3f)->vec3f{
    let neutral=vec3f(0.25,0.26,0.29)+0.35*sqrt(saturate(luma(lit)/(1.+luma(lit))));
    let tint=select(vec3f(0.035,0.42,0.91),vec3f(1.,0.58,0.115),offset>0.);
    return mix(neutral,tint,1.-exp2(-2.8*abs(offset)));
}
@fragment fn tone_fs(s:Screen)->@location(0) vec4f {
    let uv=s.uv;
    if frame.modes.x!=0u && frame.modes.x!=8u {
        let raw=fetch(uv);
        return vec4f(select(raw,gamma_encode(raw),frame.modes.x==1u||frame.modes.x==10u),1.);
    }
    let bloom=tent(second,uv)*0.25+tent(third,uv)*0.35+tent(fourth,uv)*0.4;
    var hdr=focal_sample(uv)*frame.post.x+frame.effects.x*bloom;
    var adjustment=0.;
    if frame.grade.z>0. {
        adjustment=local_adjustment(uv,hdr);
        hdr*=exp2(adjustment);
    }
    if frame.grade.w>0. {return vec4f(exposure_display(adjustment,hdr),1.);}
    let corrected=hdr*vec3f(1.+frame.post.w*0.15,1.,1.-frame.post.w*0.18);
    var color=tone(corrected);
    color=mix(vec3f(luma(color)),color,frame.post.y);
    if frame.modes.z==3u{
        color=pow(max(vec3f(0.00001),color),vec3f(frame.post.z))*pow(0.22,1.-frame.post.z);
    }else{
        color=(color-0.18)*frame.post.z+0.18;
    }
    let r=uv-vec2f(0.5);
    color*=1.-frame.effects.z*smoothstep(0.07,0.54,dot(r,r));
    let ungraded=gamma_encode(color);
    if frame.grade.x<=0. || uv.x<frame.grade.y {return vec4f(ungraded,1.);}
    let input=clamp(ungraded,vec3f(0.),vec3f(1.));
    // Sample the centers of the first and last cells at black and white.
    let size=vec3f(textureDimensions(grade_table));
    let coords=(input*(size-1.)+0.5)/size;
    let graded=textureSampleLevel(grade_table,bilinear,coords,0.).rgb;
    return vec4f(mix(input,graded,frame.grade.x),1.);
}
// Resolve in display space before overlays. The history alpha stores distance to the
// previous eye. Velocity accounts for camera, skinning, rigid bodies and foliage wind.
fn to_ycocg(c:vec3f)->vec3f{
    return vec3f(dot(c,vec3f(0.25,0.5,0.25)),(c.r-c.b)*0.5,(-c.r+2.*c.g-c.b)*0.25);
}
fn from_ycocg(c:vec3f)->vec3f{
    return vec3f(c.x+c.y-c.z,c.x+c.z,c.x-c.y-c.z);
}
fn history_texel(p:vec2f)->vec3f{
    return textureSampleLevel(second,bilinear,p,0.).rgb;
}
// Four bilinear side lobes and one center tap approximate a cubic history filter.
fn history_color(uv:vec2f)->vec3f{
    let p=uv*frame.resolution.xy;
    let q=floor(p-0.5)+0.5;
    let f=p-q;
    let a=f*(-0.5+f*(1.-f*0.5));
    let b=1.+f*f*(-2.5+1.5*f);
    let c=f*(0.5+f*(2.-1.5*f));
    let d=f*f*(-0.5+0.5*f);
    let w=b+c;
    let center=(q+c/w)*frame.resolution.zw;
    let lo=(q-1.)*frame.resolution.zw;
    let hi=(q+2.)*frame.resolution.zw;
    let value=history_texel(center)*w.x*w.y+
        (history_texel(vec2f(lo.x,center.y))*a.x+history_texel(vec2f(hi.x,center.y))*d.x)*w.y+
        (history_texel(vec2f(center.x,lo.y))*a.y+history_texel(vec2f(center.x,hi.y))*d.y)*w.x;
    return value/(w.x+w.y-w.x*w.y);
}
// Reuse the variance taps for a separable Gaussian centered on the
// unjittered pixel. Widen it during motion when fewer samples survive.
fn resolve_weights(j:f32,bandwidth:f32)->vec3f{
    let d=vec3f(-1.,0.,1.)-j;
    let w=exp2(-bandwidth*d*d);
    return w/dot(w,vec3f(1.));
}
@fragment fn temporal_fs(s:Screen)->@location(0) vec4f{
    let uv=s.uv;
    let center=vec2i(s.pixel.xy);
    let point=point_at(uv);
    let dist=min(distance(point,frame.eye.xyz),64000.);
    let jitter=frame.temporal.xy*frame.resolution.xy;
    var v=textureLoad(velocity,center,0).xy;
    if depth_at(uv)>=1. {
        let prev=frame.prev_vp*vec4f(point-frame.eye.xyz+frame.prev_eye.xyz,1.);
        v=uv-frame.temporal.xy-(prev.xy/max(prev.w,0.0001)*vec2f(0.5,-0.5)+0.5);
    }
    let speed=length(v*frame.resolution.xy);
    let moving=smoothstep(0.05,2.1,speed);
    let turn=smoothstep(4.,52.,speed);
    let bandwidth=mix(4.17,3.02,moving);
    let wx=resolve_weights(jitter.x,bandwidth);
    let wy=resolve_weights(jitter.y,bandwidth);
    var color=vec3f(0.);
    var mu=vec3f(0.);
    var m2=vec3f(0.);
    var lo=vec3f(1.e6);
    var hi=vec3f(-1.e6);
    for(var y=-1;y<=1;y++){
        for(var x=-1;x<=1;x++){
            let n=clamp(center+vec2i(x,y),vec2i(0),vec2i(frame.resolution.xy)-1);
            let sample_rgb=textureLoad(source,n,0).rgb;
            let tap=to_ycocg(sample_rgb);
            color+=wx[x+1]*wy[y+1]*sample_rgb;
            mu+=tap;
            m2+=tap*tap;
            lo=min(lo,tap);hi=max(hi,tap);
        }
    }
    // Recover low-contrast surface texture on steady shots. Bright
    // pinholes and backlit leaves retain the full reconstruction filter.
    let center_rgb=textureLoad(source,center,0).rgb;
    let recover=(1.-smoothstep(0.12,0.42,hi.x-lo.x))*(1.-moving);
    let base=mix(color,center_rgb,0.65*recover);
    let fresh=vec4f(base,dist);
    if frame.temporal.w<0.5 {return fresh;}
    let reproj=uv-v;
    if any(reproj<=vec2f(0.)) || any(reproj>=vec2f(1.)){return fresh;}
    let old_depth=textureLoad(second,pixel(reproj),0).a;
    let expected=min(distance(point,frame.prev_eye.xyz),64000.);
    let disocclusion=smoothstep(0.035,0.145,abs(old_depth-expected)/max(1.,expected));
    var history=to_ycocg(history_color(reproj));
    mu/=9.;
    let sigma=sqrt(max(vec3f(0.),m2/9.-mu*mu));
    let radius=sigma*mix(2.9,1.55,moving)+vec3f(0.009);
    let box_min=max(lo-0.012,mu-radius);
    let box_max=min(hi+0.012,mu+radius);
    let mid=(box_min+box_max)*0.5;
    let delta=history-mid;
    let extent=abs(delta)/max((box_max-box_min)*0.5,vec3f(0.001));
    history=mid+delta/max(1.,max(extent.x,max(extent.y,extent.z)));
    // Depth alone flips at subpixel silhouettes. A rapid turn revealing
    // new depth should replace history immediately, a still leaf should not.
    let reveal=disocclusion*moving;
    let stable=max(1./(frame.temporal.w+1.),0.0625+0.075*moving);
    let blend=mix(stable,1.,max(0.39*turn,reveal*(0.23+0.77*turn)));
    let c=mix(from_ycocg(history),base,blend);
    return vec4f(clamp(c,vec3f(0.),vec3f(1.1)),dist);
}
fn aa(uv:vec2f)->vec3f {
    let center=fetch(uv);
    if frame.lens.z<0.5 || frame.temporal.z>0. {return center;}
    let d=frame.resolution.zw;
    let nw=luma(fetch(uv-d));
    let ne=luma(fetch(uv+d*vec2f(1.,-1.)));
    let sw=luma(fetch(uv+d*vec2f(-1.,1.)));
    let se=luma(fetch(uv+d));
    let c=luma(center);
    let low=min(c,min(min(nw,ne),min(sw,se)));
    let high=max(c,max(max(nw,ne),max(sw,se)));
    if (high-low)<max(0.043,high*0.145){return center;}
    let edge=vec2f((sw+se)-(nw+ne),(nw+sw)-(ne+se));
    let denom=min(abs(edge.x),abs(edge.y))+max(0.008,(nw+sw+ne+se)*0.03125);
    let delta=clamp(edge/denom,vec2f(-5.),vec2f(5.))*d;
    let a=(fetch(uv-delta/6.)+fetch(uv+delta/6.))*0.5;
    let b=a*0.5+(fetch(uv-delta*0.5)+fetch(uv+delta*0.5))*0.25;
    let y=luma(b);
    return mix(center,select(b,a,y<low||y>high),0.79);
}
fn selected(p:vec2i)->bool{return entity_at(textureLoad(g_id,p,0).x)==frame.modes.w;}
@fragment fn final_fs(s:Screen)->@location(0) vec4f {
    let uv=s.uv;
    let d=frame.resolution.zw;
    var c=aa(uv);
    if frame.effects.w>0. && frame.modes.x==0u {
        let blur=0.25*(fetch(uv+vec2f(d.x,0.))+fetch(uv-vec2f(d.x,0.))+fetch(uv+vec2f(0.,d.y))+fetch(uv-vec2f(0.,d.y)));
        c+=clamp((c-blur)*frame.effects.w,vec3f(-0.035),vec3f(0.035));
    }
    if frame.modes.y==2u && abs(uv.x-0.5)<d.x {c=vec3f(0.99,0.87,0.55);}
    let p=vec2i(s.pixel.xy);
    if frame.modes.w!=0u && !selected(p) {
        if selected(p+vec2i(2,0))||selected(p-vec2i(2,0))||selected(p+vec2i(0,2))||selected(p-vec2i(0,2)) {
            c=vec3f(1.,0.69,0.24);
        }
    }
    if frame.counts.z!=0u {
        let world=point_at(uv);
        let dist=distance(world,frame.eye.xyz);
        let footprint=clamp(dist*1.3*d.y,0.001,0.27);
        let grid=abs(fract(world.xz+0.5)-0.5);
        let line=1.-smoothstep(0.,footprint,min(grid.x,grid.y));
        c=mix(c,vec3f(0.84,0.92,1.),line*0.45*(1.-smoothstep(20.,58.,dist)));
    }
    return vec4f(c,1.);
}
