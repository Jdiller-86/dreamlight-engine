@group(1) @binding(0) var g_color:texture_2d<f32>;
@group(1) @binding(1) var g_normal:texture_2d<f32>;
@group(1) @binding(2) var g_extra:texture_2d<f32>;
@group(1) @binding(3) var g_id:texture_2d<u32>;
@group(1) @binding(4) var depth:texture_depth_2d;
@group(1) @binding(5) var shadow_maps:texture_depth_2d_array;
@group(1) @binding(6) var sky_tex:texture_2d<f32>;
@group(1) @binding(7) var shadow_sampler:sampler_comparison;
@group(1) @binding(8) var bilinear:sampler;
@group(1) @binding(9) var sky_sampler:sampler;
@group(1) @binding(10) var velocity:texture_2d<f32>;
@group(2) @binding(0) var source:texture_2d<f32>;
@group(2) @binding(1) var second:texture_2d<f32>;
@group(2) @binding(2) var third:texture_2d<f32>;
@group(2) @binding(3) var fourth:texture_2d<f32>;
@group(2) @binding(4) var fifth:texture_2d<f32>;

fn fetch(uv:vec2f)->vec3f {return textureSampleLevel(source,bilinear,uv,0.).rgb;}
fn pixel(uv:vec2f)->vec2i {
    return vec2i(clamp(floor(uv*frame.resolution.xy),vec2f(0.),frame.resolution.xy-1.));
}
fn depth_at(uv:vec2f)->f32 {return textureLoad(depth,pixel(uv),0);}
fn point_at(uv:vec2f)->vec3f {
    let p=pixel(uv);
    return reconstruct((vec2f(p)+0.5)*frame.resolution.zw,textureLoad(depth,p,0));
}
fn radiance(dir:vec3f,mip:f32)->vec3f {
    let d=rotate_sky(dir);
    let uv=vec2f(atan2(d.x,-d.z)/TAU+0.5,acos(clamp(d.y,-1.,1.))/PI);
    return filtered_radiance(textureSampleLevel(sky_tex,sky_sampler,uv,mip));
}
fn sky_color(d:vec3f)->vec3f {
    let angle=max(dot(frame.sun.xyz,d),0.);
    let radius=clamp(frame.atmosphere.z,0.001,0.15);
    let disc=smoothstep(1.-sq(radius)*0.84,1.-sq(radius)*0.24,angle)*4.5;
    let glow=pow(angle,1500.)*0.35+pow(angle,38.)*0.075;
    let sky=radiance(d,0.)+frame.sun_color.xyz*frame.sun.w*(disc+glow);
    return mix(sky,sky*vec3f(0.31,0.37,0.45),frame.weather.z);
}
fn shadow_coord(p:vec3f,i:i32)->vec3f {
    let q=frame.cascades[i]*vec4f(p,1.);
    return q.xyz*vec3f(0.5,-0.5,1.)+vec3f(0.5,0.5,0.);
}
fn choose_cascade(p:vec3f)->i32 {
    let d=distance(p,frame.eye.xyz);
    return select(select(2,1,d<frame.splits.y),0,d<frame.splits.x);
}
fn sun_filter(p:vec3f,n:vec3f,i:i32,filtered:bool)->f32 {
    let nl=abs(dot(n,frame.sun.xyz));
    let units=frame.splits[i]*frame.splits.w;
    let q=shadow_coord(p+n*units*(0.9+1.8*(1.-nl))+frame.sun.xyz*units*0.75,i);
    if any(q<vec3f(0.)) || any(q>vec3f(1.)) {return 1.;}
    if !filtered || frame.counts.y==0u {
        return textureSampleCompareLevel(shadow_maps,shadow_sampler,q.xy,i,q.z);
    }
    let step=frame.splits.w*0.72;
    if frame.counts.y>=2u && frame.atmosphere.z>0. {
        // Search for blockers in light space. A finite solar disc makes branch
        // shadows wider with separation, while feet remain in contact.
        let depth_span=(max(90.,frame.splits[i])+65.)*2.;
        let seed=fract(hash12(floor((q.xy+q.z)*8192.))+frame.temporal.z*0.618034);
        let angle=seed*TAU;
        let radius=clamp(15.*frame.atmosphere.z/(2.*units),1.25,12.);
        let search=frame.splits.w*radius;
        let dims=vec2i(textureDimensions(shadow_maps));
        var blockers=0.;
        var weight=0.;
        let rotation=mat2x2f(-0.7373689,0.6754903,-0.6754903,-0.7373689);
        var rot=vec2f(cos(angle),sin(angle));
        for(var j=0;j<9;j++){
            let delta=rot*sqrt(f32(j)*0.125);
            let at=clamp(vec2i((q.xy+delta*search)*vec2f(dims)),vec2i(0),dims-1);
            let depth_delta=(q.z-textureLoad(shadow_maps,at,i,0))*depth_span;
            if depth_delta>units*0.9{
                blockers+=depth_delta;
                weight+=1.;
            }
            rot=rotation*rot;
        }
        let penumbra=clamp(blockers/max(1.,weight)*frame.atmosphere.z/(2.*units),0.77,17.);
        let samples=select(10,18,frame.counts.y>=3u);
        var filtered_value=0.;
        for (var j=0;j<samples;j++){
            let delta=rot*sqrt((f32(j)+0.5)/f32(samples))*frame.splits.w*penumbra;
            filtered_value+=textureSampleCompareLevel(shadow_maps,shadow_sampler,q.xy+delta,i,q.z);
            rot=rotation*rot;
        }
        return filtered_value/f32(samples);
    }
    var value=0.;
    for(var j=0;j<4;j++){
        let delta=vec2f(f32(j&1),f32((j>>1)&1))*2.-1.;
        value+=textureSampleCompareLevel(shadow_maps,shadow_sampler,q.xy+delta*step,i,q.z);
    }
    return value*0.25;
}
fn shadow(p:vec3f,n:vec3f)->f32 {
    let i=choose_cascade(p);
    let d=distance(frame.eye.xyz,p);
    let fade=smoothstep(0.84,1.,d/frame.splits[i]);
    var value=sun_filter(p,n,i,true);
    if fade>0. {
        var far_value=1.;
        if i<2 {far_value=sun_filter(p,n,i+1,true);}
        value=mix(value,far_value,fade);
    }
    return value;
}
// Trace a very short segment toward the solar disc at full resolution.
// Cascades cover larger occluders. Restrict the depth slab to a few pixels
// to avoid the shadows of distant branches leaking onto a nearby surface.
fn fine_shadow(p:vec3f,dist:f32,px:vec2f)->f32{
    if frame.counts.y<2u || dist>15. || frame.counts.w!=0u {return 1.;}
    let base=frame.vp*vec4f(p,1.);
    let dir=frame.vp*vec4f(frame.sun.xyz,0.);
    let offset=base.xy/base.w;
    let rate=length((dir.xy-offset*dir.w)*frame.resolution.xy*0.5)/base.w;
    if rate<2. {return 1.;}
    let noise_seed=fract(hash12(floor(px))+0.618034*frame.temporal.z);
    let steps=select(10,14,frame.counts.y==3u);
    let pitch=clamp(1./rate,0.00067,0.013);
    var shadowing=0.;
    for(var j=0;j<steps;j++){
        let k=f32(j)+noise_seed;
        let reach=(1.6+k+0.108*k*k)*pitch;
        let clip=base+dir*reach;
        let q=clip.xyz/max(0.0001,clip.w);
        let uv=q.xy*vec2f(0.5,-0.5)+0.5;
        if clip.w<=0. || any(uv<vec2f(0.)) || any(uv>vec2f(1.)){break;}
        let scene_z=depth_at(uv);
        let gap=(q.z-scene_z)*clip.w*clip.w/frame.lens.w;
        let tolerance=0.00052+0.00073*dist;
        let thickness=0.009+0.0025*dist+reach*0.23;
        let occluder=smoothstep(tolerance,tolerance*1.9,gap)*(1.-smoothstep(thickness*0.56,thickness,gap));
        let fade=1.-smoothstep(0.01,1.,k/f32(steps));
        shadowing=max(shadowing,occluder*fade);
    }
    return 1.-(1.-smoothstep(8.,15.,dist))*shadowing*0.895;
}
// Adapted from the visibility bitmask idea of Therrien, Levesque & Gilet
// (2023, arXiv:2301.11376). A slice holds 32 visibility sectors. The coordinate is a cheap monotone
// approximation of the projected cosine integral. With a face-on normal,
// the sine-squared term accounts for the growth of the rings toward the rim.
fn sector_edge(v:vec2f,n:vec2f)->u32 {
    var t=v.x*n.y-v.y*n.x;
    if dot(v,n)<=0.{t=select(-1.,1.,v.x>=0.);}
    let c=mix(t,t*abs(t),0.86*clamp(n.y,0.,1.));
    return u32(clamp(round(c*16.+16.),0.,32.));
}
fn sector_mask(v:vec2f,n:vec2f,thickness:f32)->u32{
    let a=sector_edge(normalize(v),n);
    let b=sector_edge(normalize(v-vec2f(0.,thickness)),n);
    let low=min(a,b);
    let span=max(a,b)-low;
    if span==0u{return 0u;}
    return (0xffffffffu>>(32u-span))<<low;
}
fn direct_radiance(q:vec3f,id:vec2i,out_dir:vec3f,flags:u32)->vec3f{
    let n=textureLoad(g_normal,id,0).xyz;
    let trans=f32((flags>>24u)&127u)/127.;
    let cosine=dot(n,out_dir);
    if cosine<=0. && trans<0.01{return vec3f(0.);}
    let base=textureLoad(g_color,id,0);
    let gl=textureLoad(g_extra,id,0);
    var source_color=base.rgb;
    if (flags>>31u)==0u{
        let nl=dot(n,frame.sun.xyz)*select(-1.,1.,cosine>0.);
        let direct=sun_filter(q,n,choose_cascade(q),false)*sun_cavity(gl.rgb);
        source_color=base.rgb*(max(nl,0.)+trans*max(-nl,0.)*0.46);
        if gl.g<0. {source_color=mix(base.rgb*max(nl,0.),sheet_color(gl.rgb)*max(-nl,0.),trans);}
        source_color*=(1.-base.a)*frame.sun_color.rgb*(frame.sun.w*direct/PI);
    }
    let beam=source_color+emitted(gl.rgb);
    let alignment=smoothstep(0.,0.4,abs(cosine))*select(trans,1.,cosine>0.);
    return beam*alignment*min(1.,6./max(0.01,luma(beam)));
}
fn visible_light(uv:vec2f,p:vec3f,n:vec3f,eye:vec3f,d:f32,angle:f32)->vec4f {
    // Prefer the tangent on the same side of a depth discontinuity. Detail
    // normal maps shade the final surface, but cannot occlude a flat plane.
    let sx=vec2f(frame.resolution.z,0.);
    let sy=vec2f(0.,frame.resolution.w);
    let a=point_at(uv+sx)-p;
    let b=p-point_at(uv-sx);
    let c=point_at(uv+sy)-p;
    let e=p-point_at(uv-sy);
    let dx=select(a,b,dot(a,a)>dot(b,b));
    let dy=select(c,e,dot(c,c)>dot(e,e));
    let geometric=safe_unit(cross(dy,dx));
    let geom_weight=0.85*smoothstep(0.18,0.62,dot(n,geometric));
    let normal=safe_unit(mix(n,geometric,geom_weight));
    let right=vec3f(frame.view[0].x,frame.view[1].x,frame.view[2].x);
    let up=vec3f(frame.view[0].y,frame.view[1].y,frame.view[2].y);
    let focal=length(vec3f(frame.vp[0].y,frame.vp[1].y,frame.vp[2].y))*0.5*frame.resolution.y;
    let radius=frame.contact.x;
    let span=clamp(radius*focal/d,4.,224.);
    let slices=select(2,3,frame.counts.y>2u);
    let steps=select(5,7,frame.counts.y>2u);
    var total_light=vec3f(0.);
    var total_block=0.;
    var total_weight=0.;
    for(var j=0;j<slices;j++){
        let t=(angle+f32(j)/f32(slices))*PI;
        let dir=vec2f(cos(t),sin(t));
        let axis=right*dir.x-up*dir.y;
        let tangent=safe_unit(axis-eye*dot(axis,eye));
        let nn=vec2f(dot(normal,tangent),max(0.025,dot(normal,eye)));
        let slice_weight=length(nn);
        let sn=nn/slice_weight;
        total_weight+=slice_weight;
        var mask=0u;
        let jitter=fract(angle*4.757+f32(j)*0.618);
        for(var k=0;k<steps;k++) {
            let r=(f32(k)+jitter+0.28)/f32(steps);
            let delta=dir*frame.resolution.zw*(1.3+span*r*r);
            for(var side=0;side<2;side++){
                let coord=uv+select(delta,-delta,side==0);
                if any(coord<vec2f(0.)) || any(coord>vec2f(1.)){continue;}
                let q=point_at(coord);
                let v=q-p;
                let distance2=dot(v,v);
                if distance2>radius*radius || distance2<0.00000025 {continue;}
                let id=pixel(coord);
                let flags=textureLoad(g_id,id,0).x;
                let plant=(flags&0x7f000000u)!=0u;
                let h=select(frame.contact.y,min(0.016,frame.contact.y),plant);
                let sample_plane=vec2f(dot(v,tangent),dot(v,eye))-sn*max(0.0013,0.18*d/focal);
                if abs(sample_plane.x)<0.00001{continue;}
                let fresh=sector_mask(sample_plane,sn,h)&(~mask);
                if fresh!=0u {
                    mask|=fresh;
                    let fade=1.-smoothstep(0.09,1.,distance2/(radius*radius));
                    let weight=f32(countOneBits(fresh))*fade*slice_weight;
                    total_block+=weight;
                    if frame.contact.z>0. {
                        total_light+=direct_radiance(q,id,-v*inverseSqrt(distance2),flags)*weight;
                    }
                }
            }
        }
    }
    let norm=1./max(0.001,total_weight*32.);
    return vec4f(total_light*(norm*frame.contact.z),clamp(1.-total_block*norm*frame.effects.y,0.12,1.));
}
struct Ambient {
    @location(0) visibility:vec4f,
    @location(1) bounce:vec4f,
}
// Low-resolution visibility and in-scattering. Reconstruction below is depth aware.
@fragment fn ambient_fs(s:Screen)->Ambient {
    let uv=(vec2f(pixel(s.uv))+0.5)*frame.resolution.zw;
    let z=depth_at(uv);
    let p=point_at(uv);
    let offset=p-frame.eye.xyz;
    let dist=length(offset);
    let dir=offset/dist;
    let n=textureLoad(g_normal,pixel(uv),0).xyz;
    let samples=select(12,6,frame.counts.y<2u);
    let rnd=fract(hash12(floor(s.pixel.xy))+frame.temporal.z*0.618034);
    var occ=0.;
    var bounce=vec3f(0.);
    if z<1. && frame.contact.x>0. && dist<65. {
        let incoming=visible_light(uv,p,n,-dir,dist,rnd);
        let fade=1.-smoothstep(40.,65.,dist);
        bounce=incoming.rgb*fade;
        occ=mix(1.,incoming.w,fade);
    }else if z<1. && frame.contact.x==0. && frame.effects.y>0. && dist<95. {
        let radius=min(0.75,0.21+dist*0.055);
        let size=clamp(radius*frame.resolution.y/max(dist,0.1),5.,115.);
        for(var i=0;i<samples;i++){
            let angle=rnd*TAU+f32(i)*2.399963;
            let r=(0.5+f32(i))/f32(samples);
            let delta=vec2f(cos(angle),sin(angle))*(2.2+size*r*r)*frame.resolution.zw;
            let v=point_at(uv+delta)-p;
            let l2=dot(v,v)+0.000001;
            let visibility=max(0.,(dot(n,v)-0.007)*inverseSqrt(l2)-0.075);
            occ+=visibility*max(0.,1.-l2/(radius*radius));
        }
        occ=clamp(1.-2.55*occ*frame.effects.y/f32(samples),0.16,1.);
    }else{occ=1.;}
    let start=frame.atmosphere.x;
    let end=max(start,min(dist,frame.splits.z));
    var lit=0.;
    if frame.air.x<=0. && frame.water_color.w>0. && frame.fog.w>0. && frame.sun.w>0. {
        let steps=select(select(select(36,56,frame.counts.y==3u),18,frame.counts.y==1u),10,frame.counts.y==0u);
        let ds=(end-start)/f32(steps);
        for(var i=0;i<steps;i++) {
            let d=start+ds*(f32(i)+rnd);
            let q=frame.eye.xyz+dir*d;
            let density=exp(-max(q.y-frame.water.y,0.)*frame.ground.w);
            let v=sun_filter(q,vec3f(0.),choose_cascade(q),false);
            let ramp=smoothstep(0.,max(0.01,start*0.65),d-start);
            lit+=v*exp(-frame.fog.w*(d-start))*ramp*density*ds;
        }
    }
    return Ambient(vec4f(occ,lit,min(dist,60000.),1.),vec4f(bounce,0.));
}
struct Nearby { data:vec2f, color:vec3f }
fn occlusion_and_shafts(uv:vec2f,dist:f32)->Nearby {
    let dims=vec2f(textureDimensions(source));
    let texel=1./dims;
    let center=(floor(uv*dims)+0.5)*texel;
    var sum=vec3f(0.);
    var gathered=vec3f(0.);
    for(var j=-1;j<=1;j++){for(var i=-1;i<=1;i++){
        let p=center+vec2f(f32(i),f32(j))*texel;
        let v=fetch(p);
        let delta=(p-uv)*dims;
        let w=1./(1.+dot(delta,delta)*1.55+sq((v.z-dist)*8./max(1.,dist*0.13)));
        sum+=vec3f(v.xy,1.)*w;
        if frame.contact.x>0. {gathered+=textureSampleLevel(second,bilinear,p,0.).rgb*w;}
    }}
    let inv=1./max(sum.z,0.000001);
    return Nearby(sum.xy*inv,gathered*inv);
}
fn fogged(uv:vec2f,color:vec3f,p:vec3f,dir:vec3f,shafts:f32)->vec3f {
    if frame.air.x>0.{
        let air=integrated_air(uv,p);
        return color*air.a+air.rgb;
    }
    let trans=transmittance(frame.eye.xyz,p);
    let mu=dot(frame.sun.xyz,dir);
    let haze=frame.fog.rgb*(0.22+frame.sun_color.w*0.73);
    let g=frame.atmosphere.y;
    let phase=(1.-g*g)/(4.*PI*pow(max(0.0025,1.+g*g-2.*g*mu),1.5));
    let scatter=frame.sun_color.rgb*(frame.sun.w*frame.fog.w*frame.water_color.w*phase*shafts);
    return mix(haze,color,trans)+scatter;
}

// Energy-normalized Burley diffuse. Input is perceptual roughness, not squared GGX width.
// Lagarde and de Rousiers, Moving Frostbite to Physically Based Rendering, section 3.1.
fn burley(nv:f32,nl:f32,lh:f32,r:f32)->f32 {
    let grazing=r*(0.5+2.*lh*lh)-1.;
    let angular=(1.+grazing*pow5(1.-nv))*(1.+grazing*pow5(1.-nl));
    return angular*mix(1.,1./1.51,r)/PI;
}
struct Shading {
    n:vec3f,
    v:vec3f,
    diffuse:vec3f,
    f0:vec3f,
    rough:f32,
    nv:f32,
    transmit:f32,
    through:vec3f,
    filtered:bool,
    lambert:bool,
}
fn brdf(m:Shading,l:vec3f)->vec3f {
    let signed_nl=dot(m.n,l);
    let nl=max(0.,signed_nl);
    let h=safe_unit(l+m.v);
    let nh=clamp(dot(m.n,h),0.,1.);
    let lh=clamp(dot(l,h),0.,1.);
    let a2=sq(sq(m.rough));
    let d=a2/(PI*max(sq(1.+nh*nh*(a2-1.)),1.e-9));
    let lambda_v=nl*sqrt(m.nv*m.nv*(1.-a2)+a2);
    let lambda_l=m.nv*sqrt(nl*nl*(1.-a2)+a2);
    let visibility=0.5/max(lambda_v+lambda_l,0.00001);
    let fresnel=m.f0+(vec3f(1.)-m.f0)*pow5(1.-lh);
    let fd=select(burley(m.nv,nl,lh,m.rough),1./PI,m.lambert);
    let spec=fresnel*(d*visibility)*nl;
    if m.transmit==0. {return m.diffuse*(fd*nl)+spec;}
    if m.filtered{
        // Direct light arriving from behind is diffusely transmitted,
        // with the transmitted fraction removed from front reflection.
        if signed_nl<0. {
            // The reflection half-vector vanishes for light directly
            // opposite the eye. Use the incidence and exit angles here.
            let enter=0.96*(1.-pow5(saturate(1.+signed_nl)));
            let leave=0.96*(1.-pow5(1.-m.nv));
            return m.through*(m.transmit*enter*leave*(-signed_nl)/PI);
        }
        return m.diffuse*(fd*nl*(1.-m.transmit))*(1.-fresnel)+spec;
    }
    // A foliage card without a separate filter uses a broad scattered
    // response and a forward lobe when the sun is behind the leaf.
    let reverse=clamp((0.145-signed_nl)*0.875,0.,1.);
    let alignment=clamp(dot(l,-m.v),0.,1.);
    let scatter=pow(alignment,5.);
    let back=m.through*((reverse/PI)*(0.49+0.72*scatter)*m.transmit*(1.-0.36*pow5(1.-reverse)));
    return m.diffuse*(fd*nl*(1.-0.17*m.transmit))+spec+back;
}
// Approximate the two-dimensional split-sum environment BRDF integral.
fn environment_brdf(f0:vec3f,nv:f32,rough:f32)->vec3f {
    let c=rough*vec4f(-1.,-0.0275,-0.572,0.022)+vec4f(1.,0.0425,1.04,-0.04);
    let v=min(c.x*c.x,exp2(-9.28*nv))*c.x+c.y;
    let ab=vec2f(-1.04,1.04)*v+c.zw;
    return max(vec3f(0.),f0*ab.x+ab.y);
}
// Interpolate the surrounding probe columns. The first row of each column
// can follow the terrain. Directional reach limits leaks across walls and
// steep banks. The fourth channel is a cosine-weighted sky visibility.
fn indirect_light(p:vec3f,n:vec3f)->vec4f {
    let uncovered=vec4f(0.,0.,0.,1.);
    let dims=frame.gi_dims.xyz;
    if frame.gi_dims.w==0u {return uncovered;}
    let pos=p+frame.atmosphere.w*n;
    let grid=(pos-frame.gi_origin.xyz)/frame.gi_step.xyz;
    let max_xz=vec2f(dims.xz)-1.;
    let location=clamp(grid.xz,vec2f(0.),max_xz);
    let exterior=abs(grid.xz-location);
    let fade=1.-smoothstep(0.,0.82,max(exterior.x,exterior.y));
    if fade==0. {return uncovered;}
    let cell=min(vec2u(location),dims.xz-2u);
    let f=location-vec2f(cell);
    var irradiance_sum=vec4f(0.);
    var weight_sum=0.;
    var fade_sum=0.;
    for(var j=0u;j<4u;j++){
        let corner=vec2u(j&1u,j>>1u);
        let p_xz=cell+corner;
        let weight=select(vec2f(1.)-f,f,corner>vec2u(0u));
        let index=p_xz.x+p_xz.y*dims.x*dims.y;
        let y=(pos.y-probes[index].position.y)/frame.gi_step.y;
        let gy=clamp(y,0.,f32(dims.y-1u));
        let start=min(u32(gy),dims.y-2u);
        let top_weight=gy-f32(start);
        let base=weight.x*weight.y;
        fade_sum+=base*(1.-smoothstep(0.3,1.35,abs(y-gy)));
        for(var k=0u;k<2u;k++){
            let id=index+(start+k)*dims.x;
            let coord=probes[id].position;
            let delta=pos-coord.xyz;
            let dist=length(delta);
            let toward=delta/max(0.01,dist);
            let reach=select(probes[id].negative.xyz,probes[id].positive.xyz,delta>vec3f(0.));
            let mean=dot(reach,toward*toward);
            let ray=1.-0.98*smoothstep(0.,max(0.5,0.36*mean),dist-mean);
            let orient=0.18+0.82*sq(0.5-0.5*dot(n,toward));
            let w=base*select(1.-top_weight,top_weight,k==1u)*orient*ray*coord.w;
            let sample_light=probes[id].sh[0]+n.x*probes[id].sh[1]+n.y*probes[id].sh[2]+n.z*probes[id].sh[3];
            irradiance_sum+=w*sample_light;
            weight_sum+=w;
        }
    }
    let light=irradiance_sum/max(weight_sum,0.000001);
    let sky=1.-frame.gi_step.w*(1.-clamp(light.a,0.,1.));
    return mix(uncovered,vec4f(max(light.rgb,vec3f(0.))*frame.gi_origin.w,sky),fade*fade_sum);
}
// Six decades from one millilux to a kilolux. Same ramp as the field
// plot in Studio. Only direct local lamps contribute to this reading.
fn lux_color(value:f32)->vec3f {
    let x=clamp(log2(max(0.001,value))*0.30103+3.,0.,6.);
    let colors=array<vec3f,7>(vec3f(0.042,0.058,0.074),vec3f(0.11,0.18,0.36),
        vec3f(0.07,0.48,0.70),vec3f(0.16,0.79,0.64),vec3f(0.93,0.85,0.35),
        vec3f(1.,0.42,0.12),vec3f(1.,0.96,0.86));
    let k=min(5u,u32(x));
    return mix(colors[k],colors[k+1u],x-f32(k));
}
fn lamp_debug(mode:u32,p:vec3f,n:vec3f,base:vec3f,uv:vec2f)->vec4f {
    if mode==30u {
        var count=0u;
        var group=light_list(uv,vec2f(-(frame.view*vec4f(p,1.)).z));
        loop {
            if next_light(&group)>=frame.counts.x {break;}
            count+=1u;
        }
        let x=log2(max(1.,f32(count)));
        let cold=vec3f(0.08,0.15,0.21);
        let surface=clamp(0.22*luma(base)+0.065*n.y,0.,0.19);
        var heat=mix(vec3f(0.09,0.39,0.66),vec3f(0.10,0.82,0.63),smoothstep(0.,3.,x));
        heat=mix(heat,vec3f(1.,0.74,0.21),smoothstep(3.,5.,x));
        heat=mix(heat,vec3f(1.,0.24,0.12),smoothstep(5.,7.,x));
        return vec4f(surface+0.84*select(cold,heat,count>0u),1.);
    }
    var actual=0.;
    var raw=0.;
    var local=light_list(uv,vec2f(-(frame.view*vec4f(p,1.)).z));
    loop {
        let i=next_light(&local);
        if i>=frame.counts.x {break;}
        let light=lights.lamps[i];
        let offset=light.position.xyz-p;
        let d2=dot(offset,offset);
        let inv_r2=1./max(sq(light.position.w),0.001);
        if d2*inv_r2>=1. {continue;}
        let l=offset*inverseSqrt(max(d2,0.0001));
        let value=incident_intensity(light,l,d2,inv_r2)*luma(light.color.rgb)*light.color.w;
        if value<=0. {continue;}
        let visible=lamp_visibility(light,p,n,l,sqrt(d2),shadow_maps,shadow_sampler,false);
        raw+=value;
        actual+=value*visible*select(max(dot(n,l),0.),1.,mode==29u);
    }
    if mode==28u {return vec4f(lux_color(actual),1.);}
    let tone=vec3f(0.058,0.076,0.091)+min(0.15,luma(base)*0.45);
    let mask=mix(vec3f(0.98,0.35,0.14),vec3f(0.73,0.93,0.99),actual/max(1e-7,raw));
    return vec4f(mix(tone,mask,smoothstep(0.,0.02,raw)),1.);
}
fn incident_intensity(light:Lamp,l:vec3f,d2:f32,inv_r2:f32)->f32{
    return sq(1.-sq(d2*inv_r2))/max(0.04,d2)*beam(light,-l,bilinear);
}
fn local_contribution(i:u32,p:vec3f,n:vec3f,material:Shading)->vec3f {
    let light=lights.lamps[i];
    let offset=light.position.xyz-p;
    let d2=dot(offset,offset);
    let inv_r2=1./max(sq(light.position.w),0.001);
    if d2*inv_r2>=1. {return vec3f(0.);}
    let l=offset*inverseSqrt(max(d2,0.0001));
    var falloff=incident_intensity(light,l,d2,inv_r2);
    if falloff<=0. {return vec3f(0.);}
    falloff*=lamp_visibility(light,p,n,l,sqrt(d2),shadow_maps,shadow_sampler,false);
    return brdf(material,l)*light.color.rgb*(falloff*light.color.w);
}
@fragment fn lighting_fs(s:Screen)->@location(0) vec4f {
    let pix=vec2i(s.pixel.xy);
    let depth_value=textureLoad(depth,pix,0);
    let p=reconstruct(s.uv,depth_value);
    let dist=distance(p,frame.eye.xyz);
    let v=(frame.eye.xyz-p)/dist;
    let baking=frame.counts.w==1u;
    var ambient=vec2f(1.,0.);
    var contact=vec3f(0.);
    if !baking{
        let nearby=occlusion_and_shafts(s.uv,dist);
        ambient=nearby.data;
        contact=nearby.color;
    }
    let mode=frame.modes.x;
    if mode==21u {
        if frame.air.x<=0.{return vec4f(0.,0.,0.,1.);}
        let scatter=integrated_air(s.uv,p).rgb;
        return vec4f(sqrt(1.-exp(-3.*scatter)),1.);
    }
    if depth_value>=1. {
        if baking{return vec4f(0.,0.,0.,-1.);}
        if frame.counts.w==2u{return vec4f(radiance(-v,0.)*frame.sun_color.w,1.);}
        if mode!=0u && mode!=8u { return vec4f(0.032,0.038,0.046,1.); }
        let end=frame.eye.xyz-v*min(110.,dist);
        return vec4f(fogged(s.uv,sky_color(-v),select(end,p,frame.air.x>0.),-v,ambient.y),1.);
    }
    let base=textureLoad(g_color,pix,0);
    let nr=textureLoad(g_normal,pix,0);
    let extra=textureLoad(g_extra,pix,0);
    let bits=textureLoad(g_id,pix,0).r;
    let transmit=f32((bits>>24u)&127u)/127.;
    let unlit=(bits>>31u)!=0u;
    let n=safe_unit(nr.xyz);
    if mode==28u || mode==29u || mode==30u{return lamp_debug(mode,p,n,base.rgb,s.uv);}
    let nv=clamp(abs(dot(n,v)),0.001,1.);
    let ao=ambient.x*extra.a;
    let metal=base.a;
    let rough=nr.a;
    // Non-emissive terrain stores sub-texel sun occlusion in negative red.
    var sun_vis=shadow(p,n)*sun_cavity(extra.rgb);
    if sun_vis>0.015 && dot(n,frame.sun.xyz)>-0.05 {
        sun_vis*=fine_shadow(p,dist,s.pixel.xy);
    }
    if mode==27u {
        let neutral=vec3f(0.02,0.024,0.029)+vec3f(min(0.37,luma(base.rgb))*0.31);
        let dust=mix(neutral,vec3f(0.67,0.34,0.98),sqrt(extra.z));
        let mud=mix(dust,vec3f(0.084,0.75,0.89),sqrt(extra.y));
        return vec4f(mix(mud,vec3f(1.,0.61,0.097),sqrt(extra.x)),1.);
    }
    if mode==26u {
        let neutral=vec3f(0.014,0.017,0.021)+vec3f(min(0.44,luma(base.rgb))*0.38);
        let bits=u32(extra.b);
        let palette=array<vec3f,3>(vec3f(0.98,0.44,0.09),vec3f(0.14,0.74,0.87),vec3f(0.75,0.37,0.99));
        return vec4f(neutral+palette[min(bits>>9u,2u)]*(f32(bits&511u)/511.),1.);
    }
    if mode==23u {
        let neutral=vec3f(0.016,0.019,0.021)+vec3f(min(0.32,luma(base.rgb)))*0.28;
        let material=mix(neutral,vec3f(0.048,0.56,0.70),extra.r);
        let amount=smoothstep(0.,0.31,sqrt(extra.g));
        return vec4f(mix(material,vec3f(1.,0.53,0.037),amount)*(0.53+0.47*abs(n.y)),1.);
    }
    if mode==22u {
        let scalar=0.139+0.88*min(0.38,luma(base.rgb))*ao;
        return vec4f(vec3f(0.76,0.81,0.9)*scalar*(0.49+0.51*max(n.y,0.)),1.);
    }
    if mode==20u {
        let base_tone=vec3f(0.045,0.053,0.06)+min(0.32,luma(base.rgb))*ao*vec3f(0.74,0.8,0.87);
        let swatch=select(vec3f(1.,0.39,0.058),vec3f(0.053,0.63,0.99),extra.g>extra.r);
        let amount=sqrt(min(1.,(extra.r+extra.g)*1.55));
        return vec4f(mix(base_tone,swatch*(0.58+0.42*n.y),amount),1.);
    }
    if mode==17u {
        let floor=vec3f(0.026,0.03,0.04)+min(0.34,luma(base.rgb))*0.45;
        let amount=max(0.,extra.a-dot(extra.rgb,vec3f(1.)));
        let swatch=vec3f(0.96,0.29,0.04)*extra.r+vec3f(0.05,0.59,0.93)*extra.g+
            vec3f(0.04,0.83,0.37)*extra.b+vec3f(0.80,0.15,0.88)*amount;
        return vec4f(swatch*(0.7+0.3*n.y)+floor*(1.-extra.a),1.);
    }
    if mode==14u || mode==15u || mode==16u {
        let neutral=vec3f(0.035,0.041,0.052)+min(0.43,luma(base.rgb))*ao*vec3f(0.57,0.61,0.72);
        if mode==16u {return vec4f(mix(neutral,vec3f(0.99,0.45,0.09),extra.x),1.);}
        if mode==14u {
            return vec4f(mix(neutral*(1.-extra.y*0.54),vec3f(0.08,0.94,0.64),extra.x),1.);
        }
        let hue=mix(vec3f(0.04,0.42,0.82),vec3f(1.,0.48,0.032),smoothstep(0.02,0.42,extra.x+extra.y));
        return vec4f(mix(neutral,hue,clamp(extra.x+extra.y+extra.z,0.,1.)),1.);
    }
    if mode==19u {return vec4f(sqrt(contact/(contact+vec3f(0.12))),1.);}
    if mode==1u { return vec4f(base.rgb,1.); }
    if mode==2u { return vec4f(n*0.5+0.5,1.); }
    if mode==3u { return vec4f(vec3f(rough),1.); }
    if mode==4u { return vec4f(vec3f(metal),1.); }
    if mode==5u { return vec4f(vec3f(ao),1.); }
    if mode==6u { return vec4f(vec3f(sun_vis),1.); }
    if mode==7u { return vec4f(vec3f(1.-exp(-dist*0.035)),1.); }
    if mode==9u {
        return vec4f(fract(f32(entity_at(bits))*vec3f(0.617,0.278,0.865)),1.);
    }
    if mode==10u {return vec4f(emitted(extra.rgb),1.);}
    if mode==11u {return vec4f((0.3+0.7*sun_vis)*array<vec3f,3>(vec3f(1.,0.28,0.14),vec3f(0.3,1.,0.25),vec3f(0.21,0.42,1.))[choose_cascade(p)],1.);}
    let albedo=select(base.rgb,vec3f(0.5),mode==8u);
    let f0=mix(vec3f(0.04),albedo,metal);
    let diffuse=albedo*(1.-metal);
    let lambert=frame.modes.y==1u || (frame.modes.y==2u && s.uv.x<0.5);
    let filtered=extra.g<0.;
    var through=vec3f(0.);
    if transmit>0.{
        if filtered{
            through=sheet_color(extra.rgb)*(1.-metal);
        }else{
            let leaf=mix(diffuse,vec3f(luma(diffuse)),0.125)*vec3f(1.48,1.36,1.12);
            through=min(leaf,vec3f(1.));
        }
    }
    if mode==24u {
        let neutral=vec3f(0.008,0.009,0.012)+vec3f(min(0.23,luma(base.rgb))*0.27);
        return vec4f(select(neutral,sqrt(through*transmit),transmit>0.),1.);
    }
    let material=Shading(n,v,diffuse,f0,rough,nv,transmit,through,filtered,lambert);
    let sky=irradiance(n);
    let reflection=specular_direction(n,v,rough);
    let reflected_sky=radiance(reflection,sky_mip(rough))*frame.sun_color.w;
    // Rough diffuse surfaces have almost no directional response. Fade to the
    // irradiance field's sky occlusion there and preserve the local detail on metal.
    var spec_env=reflected_sky;
    if mode==18u{
        let hdr=local_radiance(p,reflection,0.04,radiance(reflection,0.5)*frame.sun_color.w);
        return vec4f(pow(hdr/(hdr+vec3f(0.6)),vec3f(1./2.2)),1.);
    }
    let local_weight=1.-smoothstep(0.44,0.76,rough)*(1.-metal);
    if local_weight>0.001 && captures.dims.x>0u {
        spec_env=mix(spec_env,local_radiance(p,reflection,rough,reflected_sky),local_weight);
    }
    let sky_spec=environment_brdf(f0,nv,rough)*spec_env*select(mix(1.,0.34,transmit),1.,filtered);
    let spec_ao=clamp(pow(nv+ao,exp2(-16.*rough-1.))-1.+ao,0.,1.);
    let bounce=indirect_light(p,n);
    if mode==12u{return vec4f(bounce.rgb,1.);}
    if mode==13u{return vec4f(vec3f(bounce.w),1.);}
    let diffuse_env=sky*frame.sun_color.w*bounce.w+bounce.rgb;
    var indirect=diffuse_env*diffuse;
    if transmit>0.{
        let back=irradiance(-n)*frame.sun_color.w*bounce.w+bounce.rgb;
        indirect=mix(indirect,back*through,transmit*select(0.31,1.,filtered));
    }
    var color=indirect*ao+contact*extra.a*diffuse+sky_spec*spec_ao*mix(1.,bounce.w,rough);
    color+=brdf(material,frame.sun.xyz)*frame.sun_color.xyz*frame.sun.w*sun_vis;
    if frame.cluster.z==0u {
        for(var i=0u;i<frame.counts.x;i++){
            color+=local_contribution(i,p,n,material);
        }
    }else{
        var local=light_list(s.uv,vec2f(-(frame.view*vec4f(p,1.)).z));
        loop {
            let i=next_light(&local);
            if i>=frame.counts.x {break;}
            color+=local_contribution(i,p,n,material);
        }
    }
    if unlit { color=albedo; }
    color+=emitted(extra.rgb);
    if baking{return vec4f(color,dist);}
    return vec4f(fogged(s.uv,color,p,-v,ambient.y),1.);
}
