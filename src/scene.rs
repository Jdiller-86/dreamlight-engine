//! The authoring model. Serialized ids are stable across loads and are independent of runtime handles.
use anyhow::{Context, Result, bail, ensure};
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

pub type Id = u32;
pub const FORMAT: u32 = 1;
pub const MAX_ENTITIES: usize = 100_000;

macro_rules! record {
    ($name:ident { $($(#[$m:meta])* $field:ident : $ty:ty = $value:expr),* $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name { $($(#[$m])* pub $field: $ty),* }
        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $value),* }
            }
        }
    };
}
macro_rules! choices {
    ($name:ident { $first:ident $(,$variant:ident)* $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
        pub enum $name { #[default] $first, $($variant),* }
        impl $name {
            pub const ALL: &'static [Self] = &[Self::$first, $(Self::$variant),*];
        }
    };
}

record!(Transform { position: Vec3 = Vec3::ZERO, rotation: Vec3 = Vec3::ZERO, scale: Vec3 = Vec3::ONE });
impl Transform {
    pub fn at(position: Vec3) -> Self {
        Self { position, ..Self::default() }
    }
    pub fn quat(&self) -> Quat {
        let r = self.rotation * std::f32::consts::PI / 180.;
        Quat::from_euler(EulerRot::YXZ, r.y, r.x, r.z)
    }
    pub fn set_quat(&mut self, q: Quat) {
        let (y, x, z) = q.to_euler(EulerRot::YXZ);
        self.rotation = Vec3::new(x, y, z) * 180. / std::f32::consts::PI;
    }
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.quat(), self.position)
    }
    pub fn from_matrix(m: Mat4) -> Self {
        let (scale, rot, position) = m.to_scale_rotation_translation();
        let mut t = Self { position, scale, ..Self::default() };
        t.set_quat(rot.normalize());
        t
    }
}

record!(Lens { focus: f32 = 8., aperture: f32 = 0. });
impl Lens {
    pub fn from_post(p: &Post) -> Self {
        Self { focus: p.focus, aperture: p.aperture }
    }
    fn valid(&self) -> bool {
        (0.05..=10000.).contains(&self.focus) && (0.0..=8.).contains(&self.aperture)
    }
}
record!(Camera {
    #[serde(skip_serializing_if="Option::is_none")]
    lens: Option<Lens> = None,
    position: Vec3 = Vec3::new(0., 2.6, 7.),
    yaw: f32 = 0.,
    pitch: f32 = -12.,
    roll: f32 = 0.,
    fov: f32 = 58.,
    near: f32 = 0.06,
    far: f32 = 900.,
});
impl Camera {
    pub(crate) fn valid(&self) -> bool {
        self.lens.as_ref().is_none_or(Lens::valid)
            && self.position.is_finite()
            && self.near >= 0.005
            && self.far > self.near
            && self.far.is_finite()
            && self.yaw.is_finite()
            && self.roll.is_finite()
            && self.pitch.abs() < 90.
            && (5.0..=145.).contains(&self.fov)
    }
    pub fn forward(&self) -> Vec3 {
        let (s, c) = self.yaw.to_radians().sin_cos();
        let (v, h) = self.pitch.to_radians().sin_cos();
        Vec3::new(s * h, v, -c * h)
    }
    pub fn right(&self) -> Vec3 {
        let forward = self.forward();
        let (s, c) = self.roll.to_radians().sin_cos();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        right * c + right.cross(forward) * s
    }
    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward())
    }
    pub fn aim(&mut self, target: Vec3) {
        let d = (target - self.position).normalize_or_zero();
        self.yaw = d.x.atan2(-d.z).to_degrees();
        self.pitch = d.y.asin().to_degrees().clamp(-89.8, 89.8);
    }
    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_to_mat4(self.position, self.forward(), self.up())
    }
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(
            self.fov.clamp(5., 145.).to_radians(),
            aspect,
            self.near,
            self.far,
        ) * self.view()
    }
    pub fn ray(&self, uv: Vec2, aspect: f32) -> Vec3 {
        let n = uv * Vec2::new(2., -2.) + Vec2::new(-1., 1.);
        let on_near = self.view_projection(aspect).inverse().project_point3(n.extend(0.));
        (on_near - self.position).normalize_or_zero()
    }
    pub fn project(&self, p: Vec3, aspect: f32) -> Option<Vec2> {
        let clip = self.view_projection(aspect) * p.extend(1.);
        if clip.w <= self.near {
            return None;
        }
        Some(clip.truncate().truncate() / clip.w * Vec2::new(0.5, -0.5) + Vec2::splat(0.5))
    }
}

choices!(Diffuse { Burley, Lambert, Split });
choices!(Tone { Natural, Neutral, Linear, Filmic });
choices!(Quality { High, Ultra, Balanced, Low });
choices!(ViewMode {
    Lit,
    BaseColor,
    Normals,
    Roughness,
    Metallic,
    Occlusion,
    Shadows,
    Depth,
    Lighting,
    ObjectId,
    Emission,
    Cascades,
    Indirect,
    SkyVisibility,
    GroundBlend,
    Pressure,
    Banks,
    TerrainLayers,
    Reflections,
    ScreenBounce,
    Sediment,
    Scattering,
    WaterDepth,
    PlantMotion,
    Transmission,
    Exposure,
    Decals,
    Coating,
    Illuminance,
    LocalShadows,
    LightDensity
});
record!(Air {
    enabled: bool = false,
    range: f32 = 102.,
    detail: f32 = 0.,
    scale: f32 = 11.,
    drift: Vec2 = Vec2::new(0.12, 0.05),
    lights: f32 = 1.,
    history: f32 = 0.82,
});
choices!(FogShape { Ellipsoid, Box });
record!(Mist {
    shape: FogShape = FogShape::Ellipsoid,
    tint: Vec3 = Vec3::ONE,
    density: f32 = 0.05,
    feather: f32 = 0.55,
    detail: f32 = 0.48,
    scale: f32 = 2.6,
    velocity: Vec3 = Vec3::new(0.12, 0., 0.05),
    // A nonzero clearing strength removes fog instead of adding it.
    clear: f32 = 0.,
});
record!(Environment {
    #[serde(skip_serializing_if = "unchanged")]
    air: Air = Air::default(),
    sun_azimuth: f32 = -36.,
    sun_altitude: f32 = 34.,
    sun_color: Vec3 = Vec3::new(1., 0.86, 0.66),
    sun_strength: f32 = 8.5,
    sun_radius: f32 = 0.266,
    sky_light: f32 = 0.75,
    sky: String = String::new(),
    sky_rotation: f32 = 0.,
    sky_brightness: f32 = 1.,
    ground_color: Vec3 = Vec3::new(0.30, 0.25, 0.20),
    fog_color: Vec3 = Vec3::new(0.54, 0.68, 0.78),
    fog_density: f32 = 0.006,
    fog_falloff: f32 = 0.055,
    fog_start: f32 = 0.,
    anisotropy: f32 = 0.55,
    shafts: f32 = 0.8,
    wind: f32 = 0.55,
    wetness: f32 = 0.,
    rain: f32 = 0.,
    snow: f32 = 0.,
    day_minutes: f32 = 0.,
    water: bool = false,
    water_height: f32 = 0.,
    water_color: Vec3 = Vec3::new(0.04, 0.20, 0.19),
    wave_strength: f32 = 0.5,
    reflection: f32 = 1.,
    shadow_distance: f32 = 135.,
});
impl Environment {
    pub fn to_sun(&self) -> Vec3 {
        let (x, z) = self.sun_azimuth.to_radians().sin_cos();
        let (y, h) = self.sun_altitude.to_radians().sin_cos();
        Vec3::new(x * h, y, -z * h)
    }
}
record!(ColorGrade {
    amount:f32=1.,
    lut:String=String::new(),
    curves:[Vec<Vec2>;4]=std::array::from_fn(|_|vec![Vec2::ZERO,Vec2::ONE]),
});
record!(ContactLight { enabled: bool = false, radius: f32 = 0.68, thickness: f32 = 0.11, strength: f32 = 1. });
record!(LocalExposure {
    enabled: bool = false,
    shadows: f32 = 1.05,
    highlights: f32 = 0.42,
    edges: f32 = 0.58,
    detail: f32 = 0.08,
});
impl LocalExposure {
    pub fn active(&self, view: ViewMode) -> bool {
        self.enabled && matches!(view, ViewMode::Lit | ViewMode::Lighting | ViewMode::Exposure)
    }
}
record!(Post {
    #[serde(skip_serializing_if = "unchanged")]
    local_exposure: LocalExposure = LocalExposure::default(),
    #[serde(skip_serializing_if = "unchanged")]
    grade: ColorGrade = ColorGrade::default(),
    #[serde(skip_serializing_if = "unchanged")]
    contact_light: ContactLight = ContactLight::default(),
    exposure: f32 = 0.,
    contrast: f32 = 1.05,
    saturation: f32 = 1.,
    temperature: f32 = 0.,
    vignette: f32 = 0.18,
    bloom: f32 = 0.09,
    ao: f32 = 1.,
    sharpness: f32 = 0.1,
    fxaa: bool = true,
    temporal: bool = true,
    focus: f32 = 8.,
    aperture: f32 = 0.,
    diffuse: Diffuse = Diffuse::Burley,
    tonemap: Tone = Tone::Natural,
});

choices!(Landform { Flat, Hills, Ravine, Mountains, Ridge, Spur });
choices!(Brush { Raise, Lower, Smooth, Flatten, Paint, Erase, Exclude, Restore });
record!(Stroke {
    tool: Brush = Brush::Raise,
    center: Vec2 = Vec2::ZERO,
    radius: f32 = 3.,
    amount: f32 = 0.4,
    height: f32 = 0.,
    layer: u32 = 0,
    hardness: f32 = 0.22,
});
// A biome is an ordered field operation. Its scalar mask is both an input to
// later operations and a placement probability for any number of populations.
choices!(Domain {
    Terrain,
    Trail,
    Corridor,
    Anchors,
    Painted,
    Runoff,
    Scour,
    Deposits,
    Canopy,
    Image,
    WaterDepth
});
choices!(Intercept { Leaves, Opaque, Everything, Material });
choices!(Fall { Litter, Shade });
record!(Projection {
    source: Id = 0,
    parts: Intercept = Intercept::Leaves,
    material: String = String::new(),
    model: Fall = Fall::Litter,
    // World xz drift and standard deviation, in metres per metre of fall.
    drift: Vec2 = Vec2::new(0.052, -0.019),
    spread: f32 = 0.085,
    above: f32 = 0.65,
});
record!(Cover {
    image: String = String::new(),
    projection: Projection = Projection::default(),
    signature: String = String::new(),
    response: f32 = 0.95,
    levels: Vec2 = Vec2::new(0., 1.),
});
choices!(Combine { Multiply, Union, Subtract, Difference });
choices!(Relief { Offset, Level, Terrace, Erode, Pool });
record!(Rainfall {
    rain_mm: f32 = 18.,
    absorption: [f32; 4] = [0.72, 0.36, 0.48, 0.1],
    depth: Vec2 = Vec2::new(0.00025, 0.018),
});
fn unchanged<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

record!(Drainage {
    // Effective contributing area per metre of contour. No dependence on the
    // number of cells in a project, and no samples imported from outside it.
    flow: Vec2 = Vec2::new(0.54, 2.45),
    travel: f32 = 5.2,
});
record!(Erosion {
    cycles: u32 = 12,
    rain_mm: f32 = 9.,
    carry: f32 = 0.72,
    depth: f32 = 0.075,
    fill: f32 = 0.09,
    infiltration: f32 = 0.29,
    hardness: [f32; 4] = [0.22, 0.1, 0.15, 0.83],
});
fn sediment_band(v: &Vec2) -> bool {
    *v == Vec2::new(0.002, 0.025)
}
record!(Terrace { interval: f32 = 0.285, riser: f32 = 0.24, warp: f32 = 0.21 });
record!(Dab { center: Vec2 = Vec2::ZERO, radius: f32 = 3., amount: f32 = 0.5, hardness: f32 = 0.25 });
choices!(AnchorShape { Pivot, Outline, Contact });
record!(Footprint {
    shape: AnchorShape = AnchorShape::Pivot,
    // Vertical distance above and below the incoming terrain, in metres.
    tolerance: f32 = 0.08,
});
record!(Biome {
    id: Id = 1,
    name: String = "New layer".into(),
    enabled: bool = true,
    opacity: f32 = 1.,
    seed: u32 = 17,
    domain: Domain = Domain::Terrain,
    #[serde(skip_serializing_if="unchanged")]
    cover: Cover = Cover::default(),
    // Corridor control points are in world XZ. Anchors use an entity or a group.
    points: Vec<Vec2> = Vec::new(),
    anchor: Id = 0,
    #[serde(skip_serializing_if="unchanged")]
    footprint:Footprint=Footprint::default(),
    band: Vec2 = Vec2::new(0.,2.),
    feather: f32 = 0.65,
    outside: bool = false,
    elevation: Vec2 = Vec2::new(-50000.,50000.),
    falloff: f32 = 0.5,
    slope: Vec2 = Vec2::new(0.,90.),
    transition: f32 = 5.,
    // Positive curvature favors depressions, negative values favor ridges.
    curvature: f32 = 0.,
    span: f32 = 1.4,
    material_filter: Option<u32> = None,
    noise: f32 = 0.,
    wavelength: f32 = 2.,
    threshold: f32 = 0.47,
    contrast: f32 = 0.18,
    warp: f32 = 0.,
    input: Id = 0,
    combine: Combine = Combine::Multiply,
    paint: Vec<Dab> = Vec::new(),
    material: Option<u32> = None,
    coverage: f32 = 1.,
    tint: Vec3 = Vec3::ONE,
    wetness: f32 = 0.,
    #[serde(skip_serializing_if="unchanged")]
    drainage: Drainage = Drainage::default(),
    #[serde(skip_serializing_if="unchanged")]
    terrace: Terrace = Terrace::default(),
    #[serde(skip_serializing_if="unchanged")]
    erosion: Erosion = Erosion::default(),
    #[serde(skip_serializing_if="unchanged")]
    rainfall: Rainfall = Rainfall::default(),
    #[serde(skip_serializing_if="sediment_band")]
    sediment:Vec2=Vec2::new(0.002,0.025),
    relief: Relief = Relief::Offset,
    height: f32 = 0.,
    clear: f32 = 0.,
});
record!(BankProjection {
    // Zero inherits the leading surface. Otherwise this is the 1-based layer slot.
    layer: u32 = 0,
    strength: f32 = 0.,
    slope: f32 = 39.,
    scale: f32 = 1.,
});
record!(GrainScan { material: String = String::new(), size: f32 = 0.47, coverage: [f32; 4] = [1.; 4] });
record!(GroundDetail {
    #[serde(skip_serializing_if = "unchanged")]
    micro: GrainScan = GrainScan::default(),
    #[serde(skip_serializing_if = "unchanged")]
    banks: BankProjection = BankProjection::default(),
    // Distances are metres. Each layer can have a different neutral height.
    geometry: bool = false,
    #[serde(skip_serializing_if = "unchanged")]
    rounding: f32 = 0.,
    density: f32 = 1.,
    transition: f32 = 0.57,
    grain: f32 = 0.,
    clod_size: f32 = 0.13,
    clods: [f32; 4] = [0.; 4],
    shade: f32 = 0.64,
    height: [f32; 4] = [1.; 4],
    neutral: [f32; 4] = [0.5; 4],
    normal: [f32; 4] = [1.; 4],
    exposure: [f32; 4] = [1.; 4],
});
impl GroundDetail {
    fn valid(&self) -> bool {
        (0.02..=8.).contains(&self.micro.size)
            && self.micro.coverage.iter().all(|x| (0.0..=1.).contains(x))
            && self.banks.layer <= 4
            && (0.0..=1.).contains(&self.banks.strength)
            && (12.0..=80.).contains(&self.banks.slope)
            && (0.1..=8.).contains(&self.banks.scale)
            && (0.04..=6.).contains(&self.clod_size)
            && self.clods.iter().all(|v| (0.0..=0.25).contains(v))
            && (0.0..=1.).contains(&self.rounding)
            && (0.2..=2.).contains(&self.density)
            && (0.0..=1.).contains(&self.transition)
            && (0.0..=1.).contains(&self.grain)
            && (0.0..=1.).contains(&self.shade)
            && self
                .normal
                .iter()
                .chain(self.exposure.iter())
                .chain(self.height.iter())
                .all(|v| (0.0..=4.).contains(v))
            && self.neutral.iter().all(|v| (0.0..=1.).contains(v))
    }
}
record!(Terrain {
    shape: Landform = Landform::Flat,
    seed: u32 = 42,
    size: f32 = 160.,
    resolution: u32 = 256,
    base: f32 = 0.,
    amplitude: f32 = 8.,
    frequency: f32 = 1.,
    heightmap: String = String::new(),
    layers: [String;4] = Default::default(),
    tile_size: [f32;4] = [3.,2.,2.9,4.],
    tint: Vec3 = Vec3::ONE,
    relief: f32 = 0.,
    detail: GroundDetail = GroundDetail::default(),
    strokes: Vec<Stroke> = Vec::new(),
    biomes: Vec<Biome> = Vec::new(),
});
choices!(Contact { Rigid, Settle, Drape, Embed, Rooted });
/// A painted exception remains attached to its source cell or proposal
/// across recooks. Seed changes produce a new independent population.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Hash)]
pub struct Site {
    pub seed: u32,
    pub key: u32,
    /// Keep an omission on the same support when other plants are removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support: Option<[u32; 2]>,
}

choices!(Heading { Random, Fixed, Radial, Downhill, Contour, Anchor, MaskEdge });
record!(Bearing { direction: Heading = Heading::Random, yaw: f32 = 0., spread: f32 = 12., span: f32 = 0.67 });
impl Site {
    pub(crate) fn wear_key(self) -> u32 {
        crate::terrain::hash(self.key ^ self.seed)
    }
}
// Sample the triangles of the parent mesh, including each of its terrain instances.
// Angles measure tilt away from world up. A wall is 90 degrees.
record!(SurfaceScatter {
    slot: String = String::new(),
    min_slope: f32 = 0.,
    height: Vec2 = Vec2::new(0., 10000.),
    limited: bool = false,
    patch: f32 = 0.45,
    aspect: f32 = 0.,
    bias: f32 = 0.,
});
// A stain shares the lifetime and size of a placement. The supporting
// surface retains the fine detail of its own material under the new tint.
record!(Stain {
    radius: f32 = 0.055,
    tint: Vec3 = Vec3::new(0.045, 0.065, 0.009),
    strength: f32 = 0.89,
    roughness: f32 = 0.9,
    relief: f32 = 0.67,
    feather: f32 = 0.75,
});
record!(Scatter {
    #[serde(skip_serializing_if="Option::is_none")]
    stain: Option<Stain> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    on_mesh: Option<SurfaceScatter> = None,
    #[serde(skip_serializing_if="unchanged")]
    bearing: Bearing = Bearing::default(),
    #[serde(skip_serializing_if="Vec::is_empty")]
    excluded: Vec<Site> = vec![],
    // Refill selected procedural clearings. Painted exclusion and individual
    // site omissions still apply.
    #[serde(skip_serializing_if="Vec::is_empty")]
    keep_in: Vec<Id> = vec![],
    contact: Contact = Contact::Rigid,
    biome: Id = 0,
    invert: bool = false,
    density: f32 = 0.,
    influence: f32 = 1.,
    growth: f32 = 0.,
    ground_tint: f32 = 0.,
    seed: u32 = 42,
    count: u32 = 120,
    radius: f32 = 25.,
    inner: f32 = 0.,
    scale: Vec2 = Vec2::new(0.8,1.25),
    elevation: Vec2 = Vec2::new(-500.,500.),
    slope: f32 = 45.,
    clumping: f32 = 0.,
    spacing: f32 = 0.,
    align: f32 = 0.,
    tint_variance: f32 = 0.1,
    offset: f32 = 0.,
    avoid_path: f32 = 0.,
    variants: u32 = 1,
    distance: f32 = 100.,
    // Fraction of the draw range used to taper planted detail into the soil.
    #[serde(skip_serializing_if="unchanged")]
    taper: f32 = 0.,
});
// A reproducible conifer family. Height and trunk radius are ranges in
// metres. Crown start and foliage density are fractions.
choices!(TreeForm { Redwood, Fir, Snag });
record!(Species {
    form: TreeForm = TreeForm::Redwood,
    seed: u32 = 8577,
    variants: u32 = 4,
    height: Vec2 = Vec2::new(34., 52.),
    radius: Vec2 = Vec2::new(1.06, 1.91),
    flare: f32 = 1.,
    lean: f32 = 1.,
    furrows: f32 = 1.,
    rind: f32 = 1.,
    collars: f32 = 1.,
    taper: f32 = 0.65,
    branches: u32 = 65,
    crown: f32 = 0.39,
    width: f32 = 5.6,
    density: f32 = 0.9,
    deadwood: f32 = 1.,
    droop: f32 = 0.36,
    crookedness: f32 = 0.88,
    ramification: f32 = 0.86,
    spray_size: f32 = 1.095,
    moss: f32 = 0.83,
    wind: f32 = 0.17,
    tint: Vec3 = Vec3::new(0.86, 1., 0.76),
    bark: String = String::new(),
    #[serde(skip_serializing_if = "String::is_empty")]
    rind_map: String = String::new(),
    sprays: String = String::new(),
});
impl Species {
    pub fn preset(form: TreeForm) -> Self {
        match form {
            TreeForm::Redwood => Self::default(),
            TreeForm::Snag => Self {
                form,
                height: Vec2::new(11., 19.),
                radius: Vec2::new(0.105, 0.21),
                branches: 74,
                width: 3.18,
                crown: 0.32,
                taper: 0.89,
                density: 0.7,
                droop: 0.49,
                moss: 0.55,
                ..Default::default()
            },
            TreeForm::Fir => Self {
                form,
                height: Vec2::new(3.4, 6.8),
                radius: Vec2::new(0.059, 0.128),
                flare: 0.44,
                lean: 0.73,
                taper: 0.77,
                branches: 38,
                crown: 0.12,
                width: 1.55,
                droop: 0.19,
                density: 0.95,
                deadwood: 0.26,
                tint: Vec3::new(0.68, 0.91, 0.6),
                ..Default::default()
            },
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=12).contains(&self.variants)
                && self.branches <= 210
                && self.height.is_finite()
                && self.height.x >= 0.15
                && self.height.x <= self.height.y
                && self.height.y <= 250.
                && self.radius.is_finite()
                && self.radius.x > 0.
                && self.radius.x <= self.radius.y
                && self.radius.y <= 10.
                && (0.05..=18.).contains(&self.width)
                && (0.0..=1.).contains(&self.crown)
                && (0.0..=1.).contains(&self.density)
                && (0.0..=2.).contains(&self.deadwood)
                && (0.0..=1.).contains(&self.droop)
                && (0.0..=2.5).contains(&self.crookedness)
                && (0.0..=1.).contains(&self.ramification)
                && (0.1..=4.).contains(&self.spray_size)
                && (0.0..=3.).contains(&self.wind)
                && (0.1..=2.5).contains(&self.taper)
                && (0.0..=4.).contains(&self.flare)
                && (0.0..=3.).contains(&self.furrows)
                && (0.0..=2.).contains(&self.rind)
                && (0.0..=2.).contains(&self.collars)
                && (0.0..=5.).contains(&self.lean)
                && self.tint.is_finite(),
            "Invalid tree dimensions or growth settings"
        );
        Ok(())
    }
    pub fn load(root: &Path, key: &str) -> Result<Self> {
        if key == "redwood" {
            return Ok(Self::default());
        }
        if key == "snag" {
            return Ok(Self::preset(TreeForm::Snag));
        }
        let profile: Self = serde_json::from_slice(&std::fs::read(resolve(root, key)?)?)?;
        profile.validate()?;
        Ok(profile)
    }
    pub fn bark_key(&self, index: u32) -> &str {
        if !self.bark.is_empty() {
            &self.bark
        } else if self.form != TreeForm::Redwood {
            "assets/materials/pine_bark"
        } else if index % 2 == 1 {
            "assets/materials/chinese_cedar_bark"
        } else {
            "assets/materials/metasequoia_bark"
        }
    }
    pub fn spray_key(&self) -> &str {
        if self.sprays.is_empty() { "assets/materials/fir_tree_01" } else { &self.sprays }
    }
    pub fn seed_at(&self, index: u32) -> u32 {
        self.seed.wrapping_add(index.wrapping_mul(625))
    }
}
// Flexible near-field details grow in small repeated clusters. The recipe
// is project data. Each seed produces several full 3D mesh variants.
choices!(Debris { Needles, Twigs, Gravel, Leaves, Cones, Roots, Buttress, Moss, Brackets, Flare });
choices!(LeafShape { Mixed, Ovate, Heart, Lance });
record!(LeafBlade { shape: LeafShape = LeafShape::Mixed, teeth: f32 = 0.72, weathering: f32 = 0.54 });
record!(NeedleDrop { pairs: f32 = 0.26, twist: f32 = 0.63, dryness: f32 = 0.83 });
record!(Pebble { thickness: f32 = 0.55, rounding: f32 = 0.67, iron: f32 = 0.49 });
record!(Litter {
    #[serde(skip_serializing_if = "unchanged")]
    needle: NeedleDrop = NeedleDrop::default(),
    #[serde(skip_serializing_if = "unchanged")]
    pebble: Pebble = Pebble::default(),
    #[serde(skip_serializing_if = "unchanged")]
    blade: LeafBlade = LeafBlade::default(),
    kind: Debris = Debris::Needles,
    variants: u32 = 6,
    seed: u32 = 72345,
    pieces: u32 = 32,
    radius: f32 = 0.179,
    length: Vec2 = Vec2::new(0.025, 0.096),
    width: f32 = 1.,
    curl: f32 = 1.,
    alignment: f32 = 0.28,
    tint: Vec3 = Vec3::ONE,
});
impl Litter {
    pub fn preset(kind: Debris) -> Self {
        match kind {
            Debris::Needles => Self::default(),
            Debris::Twigs => {
                Self { kind, pieces: 5, radius: 0.225, length: Vec2::new(0.063, 0.27), ..Default::default() }
            }
            Debris::Gravel => {
                Self { kind, pieces: 15, radius: 0.144, length: Vec2::new(0.006, 0.038), ..Default::default() }
            }
            Debris::Leaves => {
                Self { kind, pieces: 7, radius: 0.19, length: Vec2::new(0.03, 0.103), ..Default::default() }
            }
            Debris::Cones => Self {
                kind,
                pieces: 2,
                radius: 0.13,
                length: Vec2::new(0.038, 0.073),
                variants: 4,
                ..Default::default()
            },
            Debris::Moss => Self {
                kind,
                pieces: 23,
                radius: 0.055,
                length: Vec2::new(0.009, 0.026),
                alignment: 0.12,
                ..Default::default()
            },
            Debris::Brackets => Self {
                kind,
                pieces: 4,
                radius: 0.078,
                length: Vec2::new(0.028, 0.099),
                alignment: 0.97,
                ..Default::default()
            },
            Debris::Flare => Self {
                kind,
                pieces: 1,
                radius: 0.033,
                length: Vec2::new(1.43, 2.37),
                alignment: 0.979,
                variants: 8,
                curl: 0.86,
                ..Default::default()
            },
            Debris::Buttress => Self {
                kind,
                pieces: 1,
                radius: 0.057,
                length: Vec2::new(1.64, 2.39),
                alignment: 0.966,
                variants: 6,
                curl: 1.,
                ..Default::default()
            },
            Debris::Roots => Self {
                kind,
                pieces: 2,
                radius: 0.22,
                length: Vec2::new(0.53, 1.4),
                alignment: 0.64,
                variants: 4,
                ..Default::default()
            },
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        let kind = match key {
            "pine_needles" => Debris::Needles,
            "twigs" => Debris::Twigs,
            "gravel" => Debris::Gravel,
            "fallen_leaves" => Debris::Leaves,
            "pine_cones" => Debris::Cones,
            "surface_roots" => Debris::Roots,
            "root_fan" => Debris::Buttress,
            "root_flare" => Debris::Flare,
            "moss" => Debris::Moss,
            "shelf_fungus" => Debris::Brackets,
            _ => return None,
        };
        Some(Self::preset(kind))
    }
    pub fn limit(&self) -> u32 {
        match self.kind {
            Debris::Brackets => 12,
            Debris::Moss => 64,
            Debris::Cones => 9,
            Debris::Roots => 12,
            Debris::Buttress | Debris::Flare => 4,
            Debris::Twigs => 52,
            _ => 160,
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=12).contains(&self.variants)
                && (1..=self.limit()).contains(&self.pieces)
                && self.length.is_finite()
                && self.length.x >= 0.001
                && self.length.x <= self.length.y
                && self.length.y <= 12.
                && (0.0..=20.).contains(&self.radius)
                && (0.05..=6.).contains(&self.width)
                && (0.0..=3.).contains(&self.curl)
                && (0.0..=1.).contains(&self.alignment)
                && (0.0..=1.).contains(&self.blade.teeth)
                && (0.0..=1.).contains(&self.blade.weathering)
                && (0.07..=1.45).contains(&self.pebble.thickness)
                && (0.0..=1.).contains(&self.pebble.rounding)
                && (0.0..=1.).contains(&self.pebble.iron)
                && (0.0..=1.).contains(&self.needle.pairs)
                && (0.0..=1.).contains(&self.needle.twist)
                && (0.0..=1.).contains(&self.needle.dryness)
                && self.tint.is_finite(),
            "Invalid ground cover recipe"
        );
        Ok(())
    }
    pub fn load(root: &Path, key: &str) -> Result<Self> {
        if let Some(p) = Self::from_key(key) {
            return Ok(p);
        }
        let recipe: Self = serde_json::from_slice(&std::fs::read(resolve(root, key)?)?)?;
        recipe.validate()?;
        Ok(recipe)
    }
}
choices!(Coverage { Auto, Opaque, Cutout, Blend, Glass });
impl Coverage {
    fn inherited(&self) -> bool {
        matches!(self, Self::Auto)
    }
}
fn source_opacity(v: &f32) -> bool {
    *v == -1.
}
record!(ThinLayer { amount: f32 = 0.5, filter: Vec3 = Vec3::ONE });
impl ThinLayer {
    pub fn valid(&self) -> bool {
        (0.0..=1.).contains(&self.amount)
            && self.filter.is_finite()
            && self.filter.min_element() >= 0.
            && self.filter.max_element() <= 1.
    }
}
choices!(Substrate { Steel, Alloy, Primer, Rubber });
record!(Coating {
    substrate: Substrate = Substrate::Steel,
    chips: f32 = 0.48,
    scratches: f32 = 0.57,
    grime: f32 = 0.31,
    dust: f32 = 0.24,
});
impl Coating {
    pub fn valid(&self) -> bool {
        [self.chips, self.scratches, self.grime, self.dust].iter().all(|x| (0.0..=1.).contains(x))
    }
}
record!(Surface {
    #[serde(skip_serializing_if = "Option::is_none")]
    coating: Option<Coating> = None,
    #[serde(skip_serializing_if = "Coverage::inherited")]
    coverage: Coverage = Coverage::Auto,
    #[serde(skip_serializing_if = "source_opacity")]
    opacity: f32 = -1.,
    // Empty inherits the model. A directory provides diff.jpg, normal.jpg, arm.jpg, alpha.png.
    maps: String = String::new(),
    tint: Vec3 = Vec3::ONE,
    roughness: f32 = -1.,
    metallic: f32 = -1.,
    emission: Vec3 = Vec3::ZERO,
    uv_scale: Vec2 = Vec2::ONE,
    normal: f32 = 1.,
    cutoff: f32 = -1.,
    transmission: f32 = 0.,
    #[serde(skip_serializing_if="Option::is_none")]
    thin:Option<ThinLayer> = None,
    weathering: f32 = 0.,
    #[serde(skip_serializing_if = "unchanged")]
    ground_blend: f32 = 0.,
    wind: f32 = 0.,
    #[serde(skip_serializing_if = "unchanged")]
    flexibility: f32 = 0.,
    unlit: bool = false,
});
impl Contact {
    fn rigid(&self) -> bool {
        *self == Self::Rigid
    }
}
record!(MaterialSlot { material: String = String::new(), surface: Surface = Surface::default() });
record!(Mesh {
    // Shared runtime geometry. Scene authoring keeps the intact source mesh.
    #[serde(skip)]
    fragment:Option<crate::fracture::Fragment> = None,
    // Unlisted slots inherit the whole-object material.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    slots: std::collections::BTreeMap<String,MaterialSlot> = Default::default(),
    #[serde(skip_serializing_if = "Contact::rigid")]
    contact: Contact = Contact::Rigid,
    source: String = "cube".into(),
    // A mesh index draws an individual object from a glTF collection in local space.
    part: i32 = -1,
    surface: Surface = Surface::default(),
    material: String = String::new(),
    cast_shadows: bool = true,
    lod_bias: f32 = 1.,
    // Optional full-detail range for a tall or compound mesh, at High quality.
    #[serde(skip_serializing_if = "unchanged")]
    full_detail: f32 = 0.,
});
impl Mesh {
    pub fn binding(&self, name: &str) -> (&str, &Surface) {
        self.slots.get(name).map_or((&self.material, &self.surface), |s| (&s.material, &s.surface))
    }
    /// Material editing starts at the inherited values. Removing the entry
    /// restores live inheritance instead of copying the parent again.
    pub fn edit_binding(&mut self, name: &str) -> (&mut String, &mut Surface) {
        if name.is_empty() {
            return (&mut self.material, &mut self.surface);
        }
        let slot = self
            .slots
            .entry(name.to_owned())
            .or_insert_with(|| MaterialSlot { material: self.material.clone(), surface: self.surface.clone() });
        (&mut slot.material, &mut slot.surface)
    }
}
choices!(Receiver { All, Terrain, Objects, Parent });
choices!(Pigment { Paint, Stain, Relief });
choices!(StampShape { Box, Oval, Patch });
// A unit box projects down local Y. X and Z are the dimensions of the
// image, while Y limits the projection to nearby receiving surfaces.
record!(Decal {
    // Size of the projector in its local frame, multiplied by instance scale.
    size: Vec3 = Vec3::ONE,
    maps: String = String::new(),
    tint: Vec3 = Vec3::new(0.33, 0.18, 0.09),
    opacity: f32 = 0.84,
    pigment: Pigment = Pigment::Stain,
    receiver: Receiver = Receiver::All,
    shape: StampShape = StampShape::Patch,
    order: i32 = 0,
    tiles: Vec2 = Vec2::ONE,
    feather: f32 = 0.34,
    weathering: f32 = 0.12,
    settle: f32 = 0.,
    angle: f32 = 71.,
    normal: f32 = 1.,
    roughness: f32 = -1.,
    metallic: f32 = -1.,
    seed: u32 = 1,
});
impl Decal {
    pub fn validate(&self) -> Result<()> {
        let attribute = |v: f32| v == -1. || (0.0..=1.).contains(&v);
        ensure!(
            self.size.is_finite()
                && self.size.min_element() >= 0.0001
                && self.size.max_element() <= 65536.
                && self.tint.is_finite()
                && self.tint.min_element() >= 0.
                && self.tint.max_element() <= 8.
                && self.tiles.is_finite()
                && self.tiles.min_element() >= 0.01
                && self.tiles.max_element() <= 128.
                && (0.0..=1.).contains(&self.opacity)
                && (0.0..=1.).contains(&self.feather)
                && (0.0..=1.).contains(&self.weathering)
                && (-1.0..=1.).contains(&self.settle)
                && (1.0..=90.).contains(&self.angle)
                && (0.0..=4.).contains(&self.normal)
                && attribute(self.roughness)
                && attribute(self.metallic)
                && (-32768..=32767).contains(&self.order),
            "Invalid decal material or projection"
        );
        Ok(())
    }
}
choices!(LightKind { Point, Spot });
record!(Light {
    kind: LightKind = LightKind::Point,
    color: Vec3 = Vec3::new(1., 0.76, 0.48),
    intensity: f32 = 18.,
    range: f32 = 9.,
    angle: f32 = 42.,
    flicker: f32 = 0.,
    #[serde(skip_serializing_if = "String::is_empty")]
    profile: String = String::new(),
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cast_shadows: bool = false,
});
impl Light {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (0.0..=1e12).contains(&self.intensity)
                && (0.001..=1e6).contains(&self.range)
                && (self.kind == LightKind::Point || (1.0..=175.).contains(&self.angle))
                && self.color.is_finite()
                && self.color.min_element() >= 0.
                && (0.0..=1.).contains(&self.flicker),
            "Invalid lamp settings"
        );
        if !self.profile.is_empty() {
            crate::project::portable(&self.profile)?;
            ensure!(crate::project::ext(&self.profile) == "ies", "Expected an .ies profile");
        }
        Ok(())
    }
}
choices!(MotionType { Static, Dynamic, Kinematic });
choices!(Collider { Box, Sphere, Capsule, Hull, Triangles });
record!(Body {
    motion: MotionType = MotionType::Static,
    shape: Collider = Collider::Box,
    extents: Vec3 = Vec3::splat(0.5),
    offset: Vec3 = Vec3::ZERO,
    density: f32 = 1.,
    friction: f32 = 0.65,
    bounce: f32 = 0.15,
    sensor: bool = false,
    ccd: bool = false,
    velocity: Vec3 = Vec3::ZERO,
});
choices!(BreakPattern { Cells, Chips });
choices!(Core { Stone, Wood, Alloy, Foam });
record!(Fracture {
    pattern: BreakPattern = BreakPattern::Cells,
    core: Core = Core::Stone,
    seed: u32 = 72491,
    stretch: Vec3 = Vec3::ONE,
    tint: Vec3 = Vec3::new(0.30, 0.20, 0.12),
    roughness: f32 = 0.84,
    metal: f32 = 0.,
});
impl Fracture {
    fn unchanged(&self) -> bool {
        self == &Self::default()
    }
    pub fn valid(&self) -> bool {
        self.stretch.is_finite()
            && self.stretch.min_element() >= 0.1
            && self.stretch.max_element() <= 10.
            && self.tint.is_finite()
            && self.tint.min_element() >= 0.
            && self.tint.max_element() <= 1.
            && (0.0..=1.).contains(&self.roughness)
            && (0.0..=1.).contains(&self.metal)
    }
}
record!(Breakable {
    #[serde(skip_serializing_if = "Fracture::unchanged")]
    fracture: Fracture = Fracture::default(),
    health: f32 = 20.,
    fragments: u32 = 12,
    impulse: f32 = 4.,
    lifetime: f32 = 10.,
    blast_radius: f32 = 0.,
    crater: f32 = 0.,
});
choices!(Effect { Sparks, Fire, Smoke, Motes, Fountain, Rain, Snow, Drops });
record!(DropAudio {
    clips:Vec<String> = Vec::new(),
    gain:f32=0.15,
});
record!(Emitter {
    #[serde(skip_serializing_if="Option::is_none")]
    impacts:Option<DropAudio> = None,
    effect: Effect = Effect::Sparks,
    color: Vec3 = Vec3::new(1., 0.54, 0.13),
    rate: f32 = 35.,
    speed: f32 = 2.,
    spread: f32 = 0.65,
    life: f32 = 1.5,
    radius: f32 = 0.15,
    size: f32 = 0.06,
    gravity: f32 = -1.5,
    strength: f32 = 3.,
    enabled: bool = true,
});
impl Emitter {
    pub fn drops() -> Self {
        Self {
            effect: Effect::Drops,
            impacts: None,
            color: Vec3::new(0.71, 0.82, 0.88),
            rate: 1.38,
            radius: 0.14,
            size: 0.0034,
            gravity: -9.81,
            speed: 0.07,
            life: 2.,
            strength: 1.38,
            spread: 0.73,
            enabled: true,
        }
    }
}
choices!(Bus { Effects, Ambience, Dialogue, Music });
record!(Sound {
    clip: String = String::new(),
    bus: Bus = Bus::Effects,
    gain: f32 = 0.75,
    pitch: f32 = 1.,
    radius: f32 = 15.,
    looping: bool = false,
    autoplay: bool = false,
    spatial: bool = true,
});
record!(Mixer { master: f32 = 0.8, buses: [f32; 4] = [1., 1., 1., 1.] });
record!(Animation {
    clip: usize = 0,
    speed: f32 = 1.,
    looping: bool = true,
    playing: bool = true,
    offset: f32 = 0.,
    blend_clip: usize = 0,
    blend: f32 = 0.,
    spin: Vec3 = Vec3::ZERO,
    bob: f32 = 0.,
});
choices!(Trigger {
    Start,
    Interact,
    Enter,
    Leave,
    Timer,
    Hit,
    Destroyed,
    Signal,
    Contact,
    Key,
    Collected,
    Arrive,
    Footfall,
    Goal
});
choices!(Action {
    Toggle,
    Show,
    Hide,
    Enable,
    Disable,
    Translate,
    Rotate,
    Impulse,
    Damage,
    Explode,
    Emit,
    PlaySound,
    Animate,
    FollowPath,
    PausePath,
    RestartPath,
    Signal,
    Message,
    Collect,
    Win,
    Respawn,
    LoadScene,
    SetSun,
    SetRain,
    Sequence,
    SetVariable,
    AddVariable,
    Spawn,
    Score,
    Pilot,
    Disconnect,
    Objective,
    Guide,
    ClearGuide
});
record!(WireLayout {
    input:Option<Vec2>=None,
    output:Option<Vec2>=None,
});
impl WireLayout {
    fn automatic(&self) -> bool {
        self.input.is_none() && self.output.is_none()
    }
}
record!(Rule {
    #[serde(skip_serializing_if = "WireLayout::automatic")]
    diagram: WireLayout = WireLayout::default(),
    when: Trigger = Trigger::Interact,
    event: String = String::new(),
    radius: f32 = 3.,
    interval: f32 = 2.,
    once: bool = false,
    variable: String = String::new(),
    minimum: f32 = 0.,
    action: Action = Action::Toggle,
    target: Id = 0,
    vector: Vec3 = Vec3::ZERO,
    value: f32 = 1.,
    text: String = String::new(),
    delay: f32 = 0.,
});
choices!(Behavior { Patrol, Follow, Flee, Guard });
record!(PlantVolume {
    // Position is the base in object-local space. Dimensions are in metres.
    offset: Vec3 = Vec3::ZERO,
    height: f32 = 1.7,
    radius: f32 = 0.45,
    strength: f32 = 1.,
});
record!(Agent {
    behavior: Behavior = Behavior::Patrol,
    speed: f32 = 2.,
    radius: f32 = 0.45,
    height: f32 = 0.5,
    range: f32 = 10.,
    target: Id = 0,
    path: Vec<Vec3> = vec![],
});
record!(MenuEntry {
    title: String = "Play".into(),
    description: String = String::new(),
    // Empty starts the open document, including in-memory Studio edits.
    file: String = String::new(),
    #[serde(skip_serializing_if = "String::is_empty")]
    lighting: String = String::new(),
    // Stage a walking rig for the cover while the rest of the scene stays live.
    pose: f32 = 0.,
    yaw: f32 = 0.,
});
record!(MainMenu {
    heading: String = String::new(),
    location: String = String::new(),
    entries: Vec<MenuEntry> = vec![MenuEntry::default()],
});
impl MainMenu {
    pub fn validate(&self) -> Result<()> {
        ensure!((1..=256).contains(&self.entries.len()), "Choose one to 256 start screen entries");
        for e in &self.entries {
            ensure!(!e.title.trim().is_empty(), "A start screen entry needs a title");
            ensure!(e.pose.is_finite() && e.pose >= 0. && e.yaw.is_finite(), "Invalid start screen pose");
            if !e.lighting.is_empty() {
                crate::project::portable(&e.lighting)?;
                ensure!(
                    crate::project::ext(&e.lighting) == "dlenv",
                    "Choose a .dlenv lighting setup for {}",
                    e.title
                );
            }
            if !e.file.is_empty() {
                crate::project::portable(&e.file)?;
                ensure!(
                    crate::project::ext(&e.file) == "dream" && !e.file.contains('/'),
                    "Choose a project-root .dream file for {}",
                    e.title
                );
            }
        }
        Ok(())
    }
}
// A union of round-ended segments in world XZ. A path can bend around
// a hillside without exposing the corners of a rectangular map.
record!(PlayArea {
    path: Vec<Vec2> = vec![],
    radius: f32 = 3.,
});
impl PlayArea {
    fn closest(&self, p: Vec2) -> Vec2 {
        let mut nearest = self.path[0];
        for edge in self.path.windows(2) {
            let side = edge[1] - edge[0];
            let t = (p - edge[0]).dot(side) / side.length_squared().max(1e-8);
            let q = edge[0] + side * t.clamp(0., 1.);
            if q.distance_squared(p) < nearest.distance_squared(p) {
                nearest = q;
            }
        }
        nearest
    }

    /// Keep the complete horizontal footprint inside. Projecting the
    /// requested endpoint preserves tangential motion along the edge.
    pub fn constrain(&self, p: Vec2, margin: f32) -> Vec2 {
        if self.path.is_empty() {
            return p;
        }
        let q = self.closest(p);
        let radius = (self.radius - margin).max(0.);
        if p.distance_squared(q) <= radius * radius { p } else { q + (p - q).normalize_or_zero() * radius }
    }
}
record!(Controller {
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<PlayArea> = None,
    // Empty keeps the scene playable after reaching its goal.
    #[serde(skip_serializing_if = "String::is_empty")]
    completion: String = String::new(),
    // Show the direction to the closest unused scoring interaction.
    #[serde(skip_serializing_if = "unchanged")]
    guide_goals: bool = false,
    #[serde(skip_serializing_if = "Option::is_none")]
    menu: Option<MainMenu> = None,
    // Focus response in reciprocal seconds. Zero keeps the chosen lens fixed.
    #[serde(skip_serializing_if = "unchanged")]
    autofocus: f32 = 0.,
    speed: f32 = 5.,
    jump: f32 = 5.5,
    eye_height: f32 = 1.65,
    radius: f32 = 0.33,
    reach: f32 = 4.,
    damage: f32 = 12.,
    gravity: f32 = 14.,
    fly: bool = false,
    allow_flight: bool = true,
    objective: String = String::new(),
    goal: u32 = 0,
});
record!(Keyframe {
    #[serde(skip_serializing_if="Option::is_none")]
    lens: Option<Lens> = None,
    time: f32 = 0.,
    transform: Transform = Transform::default(),
    fov: f32 = 58.,
});
record!(Track {
    // Zero targets the viewer camera. Rotation then stores pitch, yaw, roll in degrees.
    target: Id = 0,
    keys: Vec<Keyframe> = vec![],
});
record!(SoundMarker { time: f32 = 0., source: Id = 0 });
// A landing can contain two marks but has a single sound. Events have
// stable world coordinates independent of the camera that films them.
record!(ContactEvent {
    time:f32 = 0.,
    position:Vec3 = Vec3::ZERO,
    #[serde(skip_serializing_if="Option::is_none")]
    sound:Option<Sound> = None,
    #[serde(skip_serializing_if="Vec::is_empty")]
    marks:Vec<Imprint> = Vec::new(),
});
// Target is sampled in local space after all transform tracks are applied.
record!(CameraTarget {
    object: Id = 0,
    point: Vec3 = Vec3::ZERO,
    aim: f32 = 0.,
    focus: bool = true,
    bias: f32 = 0.,
    aperture: f32 = 0.4,
});
record!(Sequence {
    #[serde(skip_serializing_if="unchanged")]
    part_plants:bool = false,
    #[serde(skip_serializing_if="Option::is_none")]
    walker:Option<Track> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    subject:Option<CameraTarget> = None,
    #[serde(skip_serializing_if="Vec::is_empty")]
    contacts: Vec<ContactEvent> = Vec::new(),
    #[serde(skip_serializing_if="Vec::is_empty")]
    sounds: Vec<SoundMarker> = Vec::new(),
    name: String = "Sequence".into(),
    duration: f32 = 12.,
    autoplay: bool = false,
    looping: bool = false,
    tracks: Vec<Track> = vec![],
});

record!(Entity {
    id: Id = 0,
    name: String = "Entity".into(),
    parent: Id = 0,
    tag: String = String::new(),
    active: bool = true,
    visible: bool = true,
    locked: bool = false,
    transform: Transform = Transform::default(),
    mesh: Option<Mesh> = None,
    scatter: Option<Scatter> = None,
    light: Option<Light> = None,
    body: Option<Body> = None,
    breakable: Option<Breakable> = None,
    emitter: Option<Emitter> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    mist: Option<Mist> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    decal:Option<Decal>=None,
    sound: Option<Sound> = None,
    animation: Option<Animation> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    walker: Option<crate::walker::Walker> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    mount: Option<crate::supports::Mount> = None,
    agent: Option<Agent> = None,
    #[serde(skip_serializing_if="Option::is_none")]
    plant_volume:Option<PlantVolume> = None,
    rules: Vec<Rule> = vec![],
    script: String = String::new(),
});
impl Entity {
    pub fn surface_layer(id: Id, support: &Entity, kind: Debris) -> Self {
        let caps = kind == Debris::Brackets;
        let (name, source, density) = match kind {
            Debris::Brackets => ("Shelf fungus", "shelf_fungus", 2.4),
            Debris::Leaves => ("Leaf drift", "fallen_leaves", 13.),
            _ => ("Moss cushions", "moss", 72.),
        };
        let leaves = kind == Debris::Leaves;
        let mut layer = Self::new(id, name, Vec3::ZERO).with_mesh(source);
        layer.parent = support.id;
        layer.scatter = Some(Scatter {
            stain: (kind == Debris::Moss).then(Stain::default),
            on_mesh: Some(SurfaceScatter {
                min_slope: if caps { 64. } else { 0. },
                height: Vec2::new(0., if caps { 4. } else { 2.7 }),
                patch: if caps { 0.68 } else { 0.36 },
                ..Default::default()
            }),
            bearing: if caps {
                Bearing { direction: Heading::Downhill, spread: 4., ..Default::default() }
            } else {
                Bearing::default()
            },
            slope: if caps {
                117.
            } else if leaves {
                35.
            } else {
                91.
            },
            align: 1.,
            seed: crate::terrain::hash(id),
            density,
            tint_variance: 0.3,
            clumping: 0.68,
            spacing: if caps { 0.105 } else { 0.034 },
            scale: Vec2::new(0.59, 1.52),
            offset: if leaves { 0.002 } else { -0.003 },
            distance: if caps { 21. } else { 13. },
            variants: Litter::from_key(source).unwrap().variants,
            ..Default::default()
        });
        layer
    }
    pub fn can_host_scatter(&self) -> bool {
        self.mesh.is_some()
            && self.animation.is_none()
            && self.walker.is_none()
            && self.scatter.as_ref().is_none_or(|s| s.on_mesh.is_none())
    }
    pub fn new(id: Id, name: impl Into<String>, position: Vec3) -> Self {
        Self { id, name: name.into(), transform: Transform::at(position), ..Self::default() }
    }
    pub fn with_mesh(mut self, source: impl Into<String>) -> Self {
        self.mesh = Some(Mesh { source: source.into(), ..Mesh::default() });
        self
    }
}

// Drape positions each vertical probe column relative to the terrain.
record!(ProbeGrid {
    origin: Vec3 = Vec3::new(-8., 0.54, -8.),
    step: Vec3 = Vec3::splat(2.),
    counts: glam::UVec3 = glam::UVec3::new(9, 3, 9),
    drape: bool = true,
    resolution: u32 = 32,
    range: f32 = 36.,
    clamp: f32 = 6.,
});
impl ProbeGrid {
    pub fn count(&self) -> usize {
        self.counts.x as usize * self.counts.y as usize * self.counts.z as usize
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.origin.is_finite()
                && self.step.is_finite()
                && self.step.min_element() >= 0.05
                && self.counts.min_element() >= 2
                && self.counts.max_element() <= 256
                && self.count() <= 32768
                && matches!(self.resolution, 16 | 32 | 64 | 128)
                && (1.0..=5000.).contains(&self.range)
                && (0.01..=1000.).contains(&self.clamp),
            "Invalid probe volume. Use 2–256 probes per axis, up to 32768 total"
        );
        Ok(())
    }
    pub fn position(&self, i: usize, field: Option<&crate::terrain::Field>) -> Vec3 {
        let c = self.counts;
        let x = i as u32 % c.x;
        let y = i as u32 / c.x % c.y;
        let z = i as u32 / c.x / c.y;
        let mut p = self.origin + Vec3::new(x as f32, y as f32, z as f32) * self.step;
        if self.drape
            && let Some(f) = field
        {
            p.y += f.height(Vec2::new(p.x, p.z));
        }
        p
    }
}
pub const MAX_REFLECTIONS: usize = 8;
record!(ReflectionProbe {
    name: String = "Capture".to_string(),
    position: Vec3 = Vec3::new(0., 2., 0.),
    half_size: Vec3 = Vec3::new(8., 5., 8.),
    fade: f32 = 1.5,
    gain: f32 = 1.,
});
fn default_face(size: &u32) -> bool {
    *size == 256
}
record!(Illumination {
    #[serde(skip_serializing_if="Vec::is_empty")]
    reflections: Vec<ReflectionProbe> = vec![],
    #[serde(skip_serializing_if="default_face")]
    face_size: u32 = 256,
    grid: ProbeGrid = ProbeGrid::default(),
    file: String = String::new(),
    bounce: f32 = 1.,
    sky_occlusion: f32 = 0.68,
    bias: f32 = 0.14,
    enabled: bool = true,
});
// Impressions live separately from Terrain. A footfall never changes the
// generation key for the landscape, physics surface, probes or populations.
choices!(Print { Left, Right, Hoof, Paw, Scuff, Impact, Pad });
record!(Imprint {
    kind: Print = Print::Left,
    center: Vec2 = Vec2::ZERO,
    yaw: f32 = 0.,
    length: f32 = 0.296,
    pressure: f32 = 1.,
    // Signed X/Z slopes and world Y at the centre of a loaded rigid pad.
    #[serde(skip_serializing_if="Option::is_none")]
    bearing: Option<Vec3> = None,
});
impl Imprint {
    fn valid(&self) -> bool {
        self.center.is_finite()
            && self.yaw.is_finite()
            && (0.025..=1.6).contains(&self.length)
            && (0.01..=4.).contains(&self.pressure)
            && self.bearing.is_none_or(|b| {
                matches!(self.kind, Print::Pad | Print::Impact) && b.is_finite() && b.abs().max_element() < 1e6
            })
    }
}
record!(SoilLayer {
    sink: f32 = 0.014,
    clips: Vec<String> = Vec::new(),
});
record!(SoilResponse {
    footsteps: bool = false,
    length: f32 = 0.296,
    stride: f32 = 1.31,
    volume: f32 = 0.365,
    layers: [SoilLayer; 4] = Default::default(),
    #[serde(skip_serializing_if="Vec::is_empty")]
    splashes:Vec<String> = Vec::new(),
});
impl SoilResponse {
    pub fn depth(&self, weights: glam::Vec4, wetness: f32) -> f32 {
        let soft = std::array::from_fn(|i| self.layers[i].sink);
        (weights.dot(glam::Vec4::from_array(soft)) * (1. + 0.68 * wetness)).min(0.04)
    }
}
/// Transient contacts are rebuilt from dated events on a timeline seek.
/// Persistent footprints are independent of the lifetime of a ripple.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    pub center: Vec2,
    pub time: f32,
    pub length: f32,
    pub pressure: f32,
}
impl Touch {
    pub const SECONDS: f32 = 1.42;
    pub fn new(mark: &Imprint, time: f32) -> Self {
        Self { center: mark.center, time, length: mark.length, pressure: mark.pressure }
    }
}

record!(Scene {
    #[serde(skip_serializing_if="Vec::is_empty")]
    touches:Vec<Touch> = vec![],
    #[serde(skip_serializing_if="unchanged")]
    soil: SoilResponse = SoilResponse::default(),
    #[serde(skip_serializing_if="Vec::is_empty")]
    impressions: Vec<Imprint> = vec![],
    format: u32 = FORMAT,
    name: String = "Untitled".into(),
    camera: Camera = Camera::default(),
    spawn: Camera = Camera::default(),
    player: Controller = Controller::default(),
    environment: Environment = Environment::default(),
    illumination: Illumination = Illumination::default(),
    post: Post = Post::default(),
    terrain: Option<Terrain> = Some(Terrain::default()),
    entities: Vec<Entity> = vec![],
    #[serde(skip_serializing_if="Vec::is_empty")]
    prefabs: Vec<crate::prefab::Source> = vec![],
    sequences: Vec<Sequence> = vec![],
    mixer: Mixer = Mixer::default(),
});

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub model: Mat4,
    pub active: bool,
    pub visible: bool,
}
impl Pose {
    pub fn position(self) -> Vec3 {
        self.model.w_axis.truncate()
    }
}
impl Scene {
    pub fn next_id(&self) -> Id {
        let reserved = self.prefabs.iter().flat_map(|s| &s.instances).flat_map(|m| m.values().copied());
        self.entities.iter().map(|e| e.id).chain(reserved).max().unwrap_or(0).saturating_add(1)
    }
    pub fn get(&self, id: Id) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id)
    }
    pub fn get_mut(&mut self, id: Id) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.id == id)
    }
    pub fn descendants(&self, id: Id) -> HashSet<Id> {
        let mut ids = HashSet::from([id]);
        loop {
            let n = ids.len();
            for e in &self.entities {
                if ids.contains(&e.parent) {
                    ids.insert(e.id);
                }
            }
            if n == ids.len() {
                break;
            }
        }
        ids
    }
    pub fn poses(&self) -> HashMap<Id, Pose> {
        self.poses_with(|e, model| e.walker.as_ref().and_then(|w| w.live.as_ref()).map_or(model, |f| f.model))
    }
    pub(crate) fn poses_with(&self, mut place: impl FnMut(&Entity, Mat4) -> Mat4) -> HashMap<Id, Pose> {
        let mut poses = HashMap::with_capacity(self.entities.len() + 1);
        poses.insert(0, Pose { model: Mat4::IDENTITY, active: true, visible: true });
        for _ in 0..=64 {
            let mut finished = true;
            for e in &self.entities {
                if poses.contains_key(&e.id) {
                    continue;
                }
                if let Some(parent) = poses.get(&e.parent).copied() {
                    poses.insert(
                        e.id,
                        Pose {
                            model: place(e, parent.model * e.transform.matrix()),
                            active: e.active && parent.active,
                            visible: e.visible && parent.visible,
                        },
                    );
                } else {
                    finished = false;
                }
            }
            if finished {
                break;
            }
        }
        poses
    }
    pub fn reparent(&mut self, id: Id, parent: Id) -> Result<()> {
        ensure!(id != 0 && !self.descendants(id).contains(&parent), "Parent would form a cycle");
        if self.get(id).and_then(|e| e.scatter.as_ref()).is_some_and(|s| s.on_mesh.is_some()) {
            ensure!(
                self.get(parent).is_some_and(Entity::can_host_scatter),
                "Drag this layer to a static mesh or switch it to terrain placement first"
            );
        }
        let p = self.poses();
        let m = p.get(&parent).context("Missing parent")?.model.inverse()
            * p.get(&id).context("Missing child")?.model;
        let t = Transform::from_matrix(m);
        ensure!(m.abs_diff_eq(t.matrix(), 0.001), "The new parent would shear the child");
        let e = self.get_mut(id).unwrap();
        e.parent = parent;
        e.transform = t;
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        if let Some(menu) = &self.player.menu {
            menu.validate()?;
        }
        let air = &self.environment.air;
        ensure!(
            (1.0..=2000.).contains(&air.range)
                && (0.0..=1.).contains(&air.detail)
                && (0.01..=500.).contains(&air.scale)
                && air.drift.is_finite()
                && (0.0..=20.).contains(&air.lights)
                && (0.0..=0.98).contains(&air.history),
            "Invalid volumetric lighting settings"
        );
        let mut profiles = HashSet::new();
        for e in &self.entities {
            if let Some(light) = &e.light {
                light.validate().with_context(|| format!("Light on {}", e.name))?;
                if !light.profile.is_empty() {
                    profiles.insert(&light.profile);
                    ensure!(
                        profiles.len() <= crate::photometry::MAX_PROFILES,
                        "Too many unique light profiles"
                    );
                }
            }
            if let Some(d) = &e.decal {
                d.validate().with_context(|| format!("Decal on {}", e.name))?;
            }
            if let Some(v) = &e.mist {
                ensure!(
                    (0.0..=4.).contains(&v.density)
                        && (0.001..=1.).contains(&v.feather)
                        && (0.0..=1.).contains(&v.detail)
                        && (0.0..=1.).contains(&v.clear)
                        && (0.01..=500.).contains(&v.scale)
                        && v.tint.is_finite()
                        && v.tint.min_element() >= 0.
                        && v.velocity.is_finite(),
                    "Invalid fog volume on {}",
                    e.name
                );
            }
        }
        self.post.grade.validate()?;
        let meter = &self.post.local_exposure;
        ensure!(
            (0.0..=3.).contains(&meter.shadows)
                && (0.0..=3.).contains(&meter.highlights)
                && (0.0..=1.).contains(&meter.edges)
                && (-0.2..=0.4).contains(&meter.detail),
            "Invalid local exposure"
        );
        let c = &self.post.contact_light;
        ensure!(
            (0.01..=5.).contains(&c.radius)
                && (0.001..=3.).contains(&c.thickness)
                && (0.0..=5.).contains(&c.strength),
            "Invalid contact lighting settings"
        );
        self.illumination.grid.validate()?;
        ensure!(
            self.illumination.reflections.len() <= MAX_REFLECTIONS
                && matches!(self.illumination.face_size, 32 | 64 | 128 | 256 | 512)
                && self.illumination.reflections.iter().all(|c| c.position.is_finite()
                    && c.half_size.is_finite()
                    && c.half_size.min_element() >= 0.05
                    && c.half_size.max_element() <= 5000.
                    && (0.01..=5000.).contains(&c.fade)
                    && (0.0..=8.).contains(&c.gain)),
            "Invalid reflection volume. Use up to {MAX_REFLECTIONS} capture positions with positive dimensions"
        );
        ensure!(
            (0.05..=0.8).contains(&self.soil.length)
                && (0.05..=10.).contains(&self.soil.stride)
                && (0.0..=4.).contains(&self.soil.volume)
                && self.soil.splashes.len() <= 64
                && self.soil.layers.iter().all(|l| (0.0..=0.04).contains(&l.sink) && l.clips.len() <= 64),
            "Invalid soil response"
        );
        ensure!(
            self.impressions.len() <= 32_768 && self.impressions.iter().all(Imprint::valid),
            "Invalid track or impression"
        );
        ensure!(
            self.touches.len() <= 32
                && self.touches.iter().all(|t| t.time.is_finite()
                    && t.center.is_finite()
                    && (0.025..=1.6).contains(&t.length)
                    && (0.01..=4.).contains(&t.pressure)),
            "Invalid surface contact"
        );
        ensure!(self.format == FORMAT, "Unsupported scene format {}", self.format);
        ensure!(self.entities.len() <= MAX_ENTITIES, "Scene entity limit exceeded");
        ensure!((0.0..=120.).contains(&self.player.autofocus), "Invalid autofocus response");
        if let Some(area) = &self.player.area {
            ensure!(
                !area.path.is_empty()
                    && area.path.iter().all(|q| q.is_finite())
                    && area.radius.is_finite()
                    && area.radius > self.player.radius.max(0.06),
                "The play area needs a path and room for the player"
            );
            let start = Vec2::new(self.spawn.position.x, self.spawn.position.z);
            ensure!(
                area.constrain(start, self.player.radius).distance(start) < 0.001,
                "The player start is outside the play area"
            );
        }
        for c in [&self.camera, &self.spawn] {
            ensure!(c.valid(), "Invalid camera");
        }
        if let Some(t) = &self.terrain {
            ensure!(
                (8.0..=65536.).contains(&t.size)
                    && (16..=2048).contains(&t.resolution)
                    && t.resolution.is_power_of_two(),
                "Terrain needs a power-of-two resolution from 16 through 2048 and size 8–65536 m"
            );
            crate::ecology::validate(t)?;
            ensure!(
                (0.0..=2.).contains(&t.relief) && t.detail.valid(),
                "Invalid ground displacement or layer controls"
            );
            ensure!(
                t.tile_size.iter().all(|v| *v >= 0.01)
                    && t.strokes.iter().all(|s| s.radius > 0. && s.layer < 4),
                "Invalid terrain brush or texture scale"
            );
        }
        let mut ids = HashSet::new();
        for e in &self.entities {
            ensure!(
                e.id > 0 && e.id < 16_000_000 && ids.insert(e.id),
                "Invalid or repeated entity id {}",
                e.id
            );
            let t = &e.transform;
            ensure!(
                t.position.is_finite()
                    && t.rotation.is_finite()
                    && t.scale.is_finite()
                    && t.scale.min_element() >= 0.0001,
                "Invalid transform on {}",
                e.name
            );
            if let Some(s) = &e.mount {
                s.validate()?;
                ensure!(
                    e.walker.is_none()
                        && e.animation.is_none()
                        && e.breakable.is_none()
                        && e.scatter.is_none()
                        && e.mesh.as_ref().is_some_and(|m| m.part < 0 && m.contact == Contact::Rigid)
                        && e.body.as_ref().is_none_or(|b| b.motion == MotionType::Static),
                    "Adjustable supports need a whole, rigid static model on {}",
                    e.name
                );
            }
            if let Some(w) = &e.walker {
                w.validate(e)?;
            }
            if let Some(v) = &e.plant_volume {
                ensure!(
                    v.offset.is_finite()
                        && (0.02..=12.).contains(&v.radius)
                        && (0.02..=32.).contains(&v.height)
                        && (0.0..=2.).contains(&v.strength),
                    "Invalid plant volume on {}",
                    e.name
                );
            }
            if let Some(m) = &e.mesh {
                ensure!(
                    (0.0..=1.5).contains(&m.surface.ground_blend)
                        && (0.0..=1.).contains(&m.surface.flexibility)
                        && m.surface.coating.as_ref().is_none_or(Coating::valid)
                        && m.surface.thin.as_ref().is_none_or(ThinLayer::valid)
                        && m.slots.iter().all(|(key, slot)| !key.is_empty()
                            && (0.0..=1.5).contains(&slot.surface.ground_blend)
                            && (0.0..=1.).contains(&slot.surface.flexibility)
                            && slot.surface.coating.as_ref().is_none_or(Coating::valid)
                            && slot.surface.thin.as_ref().is_none_or(ThinLayer::valid))
                        && (0.0..=10000.).contains(&m.full_detail),
                    "Invalid material blend or detail range on {}",
                    e.name
                );
            }
            for rule in &e.rules {
                ensure!(
                    [rule.diagram.input, rule.diagram.output]
                        .into_iter()
                        .flatten()
                        .all(|p| p.is_finite() && p.abs().max_element() <= 1e7)
                        && rule.vector.is_finite()
                        && rule.delay.is_finite()
                        && rule.minimum.is_finite()
                        && rule.radius.is_finite()
                        && rule.interval.is_finite()
                        && rule.value.is_finite(),
                    "Invalid logic connection on {}",
                    e.name
                );
            }
            if let Some(b) = &e.breakable {
                ensure!(
                    b.fracture.valid()
                        && b.health.is_finite()
                        && b.health > 0.
                        && [b.lifetime, b.impulse, b.blast_radius, b.crater]
                            .iter()
                            .all(|v| v.is_finite() && *v >= 0.),
                    "Invalid breakable settings on {}",
                    e.name
                );
            }
            if let Some(audio) = e.emitter.as_ref().and_then(|e| e.impacts.as_ref()) {
                ensure!(
                    audio.clips.len() <= 64 && (0.0..=4.).contains(&audio.gain),
                    "Invalid drop audio on {}",
                    e.name
                );
            }
            if let Some(b) = &e.body {
                ensure!(b.extents.min_element() > 0. && b.density > 0., "Invalid collider on {}", e.name);
                ensure!(
                    b.motion != MotionType::Dynamic || e.parent == 0,
                    "Dynamic bodies must be roots ({})",
                    e.name
                );
            }
            if let Some(s) = &e.scatter {
                if let Some(mark) = &s.stain {
                    ensure!(
                        (0.001..=4.).contains(&mark.radius)
                            && mark.tint.is_finite()
                            && mark.tint.min_element() >= 0.
                            && mark.tint.max_element() <= 1.
                            && [mark.strength, mark.relief, mark.feather, mark.roughness]
                                .iter()
                                .all(|v| (0.0..=1.).contains(v)),
                        "Invalid contact stain on {}",
                        e.name
                    );
                }
                if let Some(surface) = &s.on_mesh {
                    let support = self.get(e.parent).context("A surface scatter needs a parent mesh")?;
                    ensure!(
                        support.can_host_scatter(),
                        "Use a static mesh or a terrain population as the surface for {}",
                        e.name
                    );
                    ensure!(
                        s.contact == Contact::Rigid
                            && (0.0..=180.).contains(&s.slope)
                            && (0.0..=s.slope).contains(&surface.min_slope)
                            && (0.001..=10000.).contains(&surface.patch)
                            && surface.height.is_finite()
                            && surface.height.x <= surface.height.y
                            && surface.aspect.is_finite()
                            && (0.0..=1.).contains(&surface.bias),
                        "Invalid mesh coverage on {}",
                        e.name
                    );
                }
                ensure!(
                    !s.keep_in.contains(&0) && s.keep_in.windows(2).all(|w| w[0] < w[1]),
                    "Clearing IDs on {} must be unique, positive and sorted",
                    e.name
                );
                ensure!((0.0..=1.).contains(&s.taper), "Invalid distance taper on {}", e.name);
                ensure!(
                    s.density.is_finite()
                        && s.density >= 0.
                        && (s.on_mesh.is_some()
                            || s.density == 0.
                            || s.radius * s.radius * s.density <= 350_000.),
                    "Population on {} exceeds 1.4 million cells. Reduce its radius or density",
                    e.name
                );
                ensure!(
                    s.count <= 1_000_000 && s.radius > 0. && s.scale.min_element() > 0. && s.variants > 0,
                    "Invalid scatter on {}",
                    e.name
                );
                ensure!(
                    s.bearing.yaw.is_finite()
                        && (0.0..=180.).contains(&s.bearing.spread)
                        && (0.001..=1000.).contains(&s.bearing.span),
                    "Invalid scatter bearing on {}",
                    e.name
                );
            }
        }
        crate::prefab::validate(self, &ids)?;
        ensure!(
            self.poses().len() == ids.len() + 1,
            "Hierarchy contains an invalid parent, cycle, or more than 64 levels"
        );
        for s in &self.sequences {
            if let Some(c) = &s.subject {
                ensure!(
                    ids.contains(&c.object)
                        && c.point.is_finite()
                        && c.bias.is_finite()
                        && (0.0..=1.).contains(&c.aim)
                        && (0.0..=8.).contains(&c.aperture),
                    "Invalid camera target in {}",
                    s.name
                );
            }
            ensure!(
                s.duration > 0.
                    && s.duration.is_finite()
                    && s.walker.as_ref().is_none_or(|v| v.target == 0 && !v.keys.is_empty())
                    && s.tracks.iter().chain(s.walker.iter()).all(|t| t
                        .keys
                        .windows(2)
                        .all(|k| k[0].time < k[1].time)
                        && t.keys.iter().all(|k| k.time.is_finite()
                            && k.time >= 0.
                            && k.transform.position.is_finite()
                            && k.lens.as_ref().is_none_or(Lens::valid))),
                "Check the duration, lens values and key order in {}",
                s.name
            );
            ensure!(
                s.contacts.len() <= 32768
                    && s.contacts.windows(2).all(|c| c[0].time <= c[1].time)
                    && s.contacts.iter().all(|c| c.time.is_finite()
                        && c.time >= 0.
                        && c.position.is_finite()
                        && c.marks.len() <= 2
                        && c.marks.iter().all(Imprint::valid)
                        && c.sound
                            .as_ref()
                            .is_none_or(|v| !v.looping && v.pitch > 0. && v.gain >= 0. && v.radius >= 0.)),
                "Invalid or unsorted ground contacts in {}",
                s.name
            );
            ensure!(
                s.sounds.iter().all(|m| m.time.is_finite() && m.time >= 0. && ids.contains(&m.source)),
                "A sound marker in {} needs a valid source or time",
                s.name
            );
        }
        Ok(())
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let scene: Self = serde_json::from_slice(bytes)?;
        scene.validate()?;
        Ok(scene)
    }
    pub fn load(path: &Path) -> Result<Self> {
        Self::decode(&std::fs::read(path).with_context(|| format!("Reading {}", path.display()))?)
            .with_context(|| format!("Opening {}", path.display()))
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        ensure!(
            !self.entities.iter().any(|e| e.mesh.as_ref().is_some_and(|m| m.fragment.is_some())),
            "Save the source scene before fracture. Simulated debris is temporary"
        );
        let mut v = serde_json::to_value(self)?;
        // Keep diffs useful. Defaults are frozen per format version.
        let defaults = serde_json::to_value(Entity::default())?;
        for item in v["entities"].as_array_mut().unwrap() {
            item.as_object_mut().unwrap().retain(|k, v| defaults.get(k) != Some(v));
        }
        let mut bytes = serde_json::to_vec_pretty(&v)?;
        bytes.push(b'\n');
        Ok(bytes)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        atomic_write(path, &self.encode()?)
    }
}

/// Store adjacent to the destination, flush, then replace in a single filesystem operation.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp)?;
    let result = (|| -> Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

/// Project references are relative and portable. Resolve links before reading.
pub fn resolve(root: &Path, relative: &str) -> Result<PathBuf> {
    let reference = Path::new(relative);
    if relative.is_empty()
        || relative.contains(['\\', ':'])
        || reference.components().any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        bail!("Expected a project-relative path, got {relative:?}");
    }
    let root = root.canonicalize()?;
    let path = root.join(reference).canonicalize().with_context(|| format!("Missing asset {relative}"))?;
    ensure!(path.starts_with(&root), "Reference leaves project folder: {relative}");
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_hierarchy() {
        let mut s = Scene::default();
        s.entities.push(Entity::new(2, "Child", Vec3::Y).with_mesh("sphere"));
        s.entities.push(Entity::new(1, "Parent", Vec3::X));
        s.reparent(2, 1).unwrap();
        assert!(s.reparent(1, 2).is_err());
        assert_eq!(s.poses()[&2].position(), Vec3::Y);
        assert_eq!(Scene::decode(&s.encode().unwrap()).unwrap(), s);
        s.entities[1].parent = 2;
        assert!(s.validate().is_err());
    }
    #[test]
    fn project_and_unproject() {
        let camera = Camera::default();
        let uv = Vec2::new(0.25, 0.7);
        let p = camera.position + camera.ray(uv, 1.8) * 8.;
        assert!(camera.project(p, 1.8).unwrap().distance(uv) < 0.0001);
    }
}
