use naga::valid::{Capabilities, ValidationFlags, Validator};
fn validate(text: String) {
    let module = naga::front::wgsl::parse_str(&text).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
    Validator::new(ValidationFlags::all(), Capabilities::CUBE_ARRAY_TEXTURES)
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
}
#[test]
fn decal_projection() {
    validate(format!("{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/decal.wgsl")));
}
#[test]
fn angular_sky_filter() {
    validate(include_str!("../shaders/sky_filter.wgsl").to_owned());
}
#[test]
fn exposure_meter() {
    validate(include_str!("../shaders/exposure.wgsl").to_owned());
}
#[test]
fn inspection() {
    validate(include_str!("../shaders/inspect.wgsl").to_owned());
}
#[test]
fn mesh_stages() {
    validate(format!(
        "{}\n{}",
        include_str!("../shaders/common.wgsl"),
        include_str!("../shaders/geometry.wgsl")
    ));
}
#[test]
fn effects_stages() {
    validate(format!(
        "{}\n{}",
        include_str!("../shaders/common.wgsl"),
        include_str!("../shaders/effects.wgsl")
    ));
}
#[test]
fn compact_visible_indices() {
    validate(format!(
        "{}\n{}",
        include_str!("../shaders/common.wgsl"),
        include_str!("../shaders/visibility.wgsl")
    ));
}
#[test]
fn atmospheric_scattering() {
    validate(format!("{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/air.wgsl")));
}
#[test]
fn screen_stages() {
    validate(format!(
        "{}\n{}\n{}",
        include_str!("../shaders/common.wgsl"),
        include_str!("../shaders/lighting.wgsl"),
        include_str!("../shaders/post.wgsl")
    ));
}
