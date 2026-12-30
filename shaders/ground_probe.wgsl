// Inspection only. Follow the same projected lattice, morph, triangle
// diagonal and material filtering as the colour pass. A sub-centimetre
// scan on its own would overestimate the peaks on distant coarse tiles.
@group(3) @binding(5) var<storage,read_write> ground_samples:array<vec4f>;

fn ground_triangle(p:vec2f,a:vec2f,b:vec2f,c:vec2f)->vec3f{
    let u=b-a;
    let v=c-a;
    let q=p-a;
    let det=u.x*v.y-v.x*u.y;
    if abs(det)<1.e-10 {return vec3f(-1.);}
    let bc=vec2f(q.x*v.y-v.x*q.y,u.x*q.y-q.x*u.y)/det;
    return vec3f(1.-bc.x-bc.y,bc);
}
fn ground_signal(cell:vec2f,o:Object)->vec4f{
    let result=ground_at(cell,o,false,false);
    return vec4f(result.world.y,result.surface,result.macro_height,result.compact);
}
// Match the draw queue's tile test, then its optional 4 or 2 cell patch.
fn lattice_span(start:vec2f,width:f32,o:Object)->f32{
    let step=o.model[0].z;
    let size=o.model[0].w;
    let radius=o.model[1].z;
    let high=o.model[1].w;
    let lo=(start-0.5*size)*step;
    let hi=lo+vec2f(width*step);
    let near=clamp(frame.eye.xz,lo,hi);
    var dist=length(vec3f(near-frame.eye.xz,high));
    let focus=frame.detail_focus;
    if focus.z>0. {
        let closest=clamp(focus.xy,lo,hi);
        dist=min(dist,radius*(focus.w+max(0.,distance(closest,focus.xy)-focus.z)*0.41));
    }
    var span=1.;
    for(var i=0;i<5;i++){
        if dist>=radius*span {break;}
        span*=0.5;
    }
    return span;
}
fn sample_lattice(p:vec2f,o:Object)->vec4f{
    let step=o.model[0].z;
    let size=o.model[0].w;
    let radius=o.model[1].z;
    let high=o.model[1].w;
    let cell=clamp(p/step+0.5*size,vec2f(0.),vec2f(size));
    var start=min(floor(cell/8.)*8.,vec2f(size-8.));
    var span=lattice_span(start,8.,o);
    let width=min(8.,64.*span);
    if width<8. {
        start=min(floor(cell/width)*width,vec2f(size-width));
        span=lattice_span(start,width,o);
    }
    let origin=min(floor(cell/span)*span,start+vec2f(width-span));
    let lod=vec4f(span,select(2.*radius*span,0.,span>=1.),radius,high);
    // A vertex can only collapse towards a lower index, stopping at the
    // nearest whole cell. Almost every query is in the first triangle pair.
    let count=vec2u((min(floor(origin)+1.,start+width)-origin)/span);
    for(var y=0u;y<count.y;y++){
        for(var x=0u;x<count.x;x++){
            let corner=origin+vec2f(f32(x),f32(y))*span;
            let a=landscape_morph(corner,step,size,lod);
            let b=landscape_morph(corner+vec2f(0.,span),step,size,lod);
            let c=landscape_morph(corner+vec2f(span,0.),step,size,lod);
            let d=landscape_morph(corner+span,step,size,lod);
            var bary=ground_triangle(cell,a,b,c);
            var outer=a;
            if any(bary<vec3f(-0.00008)){
                bary=ground_triangle(cell,d,b,c);
                outer=d;
            }
            if all(bary>=vec3f(-0.00008)){
                return ground_signal(outer,o)*bary.x+ground_signal(b,o)*bary.y+ground_signal(c,o)*bary.z;
            }
        }
    }
    return vec4f(0.,0.,0.,-1.);
}
@compute @workgroup_size(64)
fn ground_read(@builtin(global_invocation_id) thread:vec3u){
    if thread.x>=arrayLength(&ground_samples){return;}
    let point=ground_samples[thread.x].xy;
    ground_samples[thread.x]=sample_lattice(point,objects[frame.land.x]);
}
