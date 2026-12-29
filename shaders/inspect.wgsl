// Resolve a single shaded sample on demand without copying full-sized depth.
@group(0) @binding(0) var<storage,read_write> result:array<vec4f>;
@group(0) @binding(1) var color:texture_2d<f32>;
@group(0) @binding(2) var normal:texture_2d<f32>;
@group(0) @binding(3) var extra:texture_2d<f32>;
@group(0) @binding(4) var id:texture_2d<u32>;
@group(0) @binding(5) var depth:texture_depth_2d;
@group(0) @binding(6) var lit:texture_2d<f32>;
@group(0) @binding(7) var motion:texture_2d<f32>;
@compute @workgroup_size(1)
fn probe(){
    let xy=vec2i(result[0].xy);
    let flags=textureLoad(id,xy,0).x;
    result[0]=vec4f(f32(flags&0xffffffu),f32((flags>>24u)&127u)/127.,f32(flags>>31u),textureLoad(depth,xy,0));
    result[1]=textureLoad(color,xy,0);
    result[2]=textureLoad(normal,xy,0);
    result[3]=textureLoad(extra,xy,0);
    result[4]=textureLoad(lit,xy,0);
    result[5]=textureLoad(motion,xy,0);
}
