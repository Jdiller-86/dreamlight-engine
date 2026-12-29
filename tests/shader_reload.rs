use anyhow::Result;
use dreamlight::{
    render::{shaders::ShaderSet, *},
    scene::*,
};
use glam::Vec3;
use std::{borrow::Cow, path::Path};

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn shader_failure_preserves_the_active_gpu_pipelines_and_scene() -> Result<()> {
    let mut scene = Scene::default();
    scene.camera.position = Vec3::Y;
    scene.camera.pitch = 0.;
    scene.environment.air.enabled = true;
    scene.post.temporal = false;
    scene.entities.push(Entity::new(1, "Object", Vec3::new(0., 1., -3.)).with_mesh("cube"));
    let mut dust = Entity::new(2, "Dust", Vec3::new(0., 0.8, -2.));
    dust.emitter = Some(Emitter::default());
    scene.entities.push(dust);
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [336, 204], Quality::High, "")?;
    let options = Options::default();
    let capture = |r: &mut Renderer| -> Result<Vec<u8>> {
        r.render(&scene, &scene.camera, &options)?;
        Ok(r.capture()?.into_raw())
    };
    let initial = capture(&mut r)?;
    let mut green = ShaderSet::default();
    green.0[3] = Cow::Owned(green.0[3].replace("var c=aa(uv);", "var c=vec3f(0.,1.,0.);"));
    let generation = r.generation;
    r.install_shaders(&green)?;
    let altered = capture(&mut r)?;
    assert_ne!(initial, altered);
    assert!(altered.as_chunks::<4>().0.iter().all(|px| px[1] > 243 && px[0] < 12 && px[2] < 12));
    let mut invalid = ShaderSet::default();
    invalid.0[3] = Cow::Borrowed("fn rejected(");
    let error = r.install_shaders(&invalid).unwrap_err();
    assert!(error.to_string().contains("post.wgsl"));
    assert_eq!(altered, capture(&mut r)?);
    // Valid WGSL, incompatible with the five target GPU render pass.
    let mut bad_output = ShaderSet::default();
    bad_output.0[1] =
        Cow::Owned(bad_output.0[1].replace("@location(4) motion:vec2f", "@location(6) motion:vec2f"));
    assert!(bad_output.validate().is_err());
    assert!(r.install_shaders(&bad_output).is_err());
    // The device checks inter-stage linking. This varying has no producer.
    let mut bad_link = ShaderSet::default();
    bad_link.0[5] = Cow::Owned(
        bad_link.0[5]
            .replace("sprite_fs(v:ParticleVertex)", "sprite_fs(v:ParticleVertex, @location(7) unlinked:vec2f)")
            .replace("v.clip.xy", "(v.clip.xy+unlinked)"),
    );
    bad_link.validate()?;
    let error = r.install_shaders(&bad_link).unwrap_err();
    assert!(error.to_string().contains("location") || error.to_string().contains("Location"), "{error}");
    assert_eq!(altered, capture(&mut r)?);
    r.install_shaders(&ShaderSet::default())?;
    let restored = capture(&mut r)?;
    assert_eq!(initial, restored);
    assert_eq!(generation, r.generation);
    Ok(())
}
