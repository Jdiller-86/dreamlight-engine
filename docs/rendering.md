# From a trail mask to a frame

Canopy is an authored scene. Its path, hero trees, instruments, cable route and camera moves establish the composition. Scans supply surface detail and species. Deterministic rules fill the ground between those landmarks. Open [the scene](../projects/Stillwater/Canopy.dream) to inspect the actual numbers or [the Rust recipe](../examples/ridge.rs) to see where the choices came from.

## Working in metres

The world uses Y up. Positions and lengths are in metres and editor angles are in degrees. A [field](../src/terrain.rs) stores terrain height, material weights, tint and masks on an XZ grid. Brushes, a heightmap or the procedural landform determine the base. [Biome masks](../src/ecology.rs) evaluate in stack order. A layer can filter elevation, slope, curvature, source material or a preceding mask. Corridors use path distance. Anchor masks follow selected scene entities.

The [runoff pass](../src/terrain/drainage.rs) visits cells from high to low, distributes flow to lower neighbors by squared downhill grade and applies distance-based absorption. Closed pits receive water but cannot send it back uphill. The result is an art-directed deposition mask. A hydrodynamic simulation would also have to track water depth and velocity over time.

A scatter population can use a fixed number of candidates or a density on jittered world cells. Each accepted site gets a stable identity, pose and scale. The renderer stores instance transforms in spatial groups. Editing a mask regenerates dependent placement. Moving the camera changes visibility and detail levels without reseeding the world. [Species](../src/geometry/redwood.rs) and [litter](../src/geometry/litter.rs) produce actual meshes, including multi-piece patches of needles, twig fragments, stones, cones and exposed roots.

A single detail scan can cover two scales. At close range a rotated, finer sample contributes slopes, local contrast and roughness. The screen footprint limits that contribution before individual grains disappear. Both frequencies use the material coverage sliders and fade under a compressed boot print. Damp soil darkens according to the surface roughness. Only hollows with enough moisture develop a smooth film. The [wet material study by Jensen et al.](https://graphics.ucsd.edu/~henrik/papers/egwr99/) describes absorption and free surface water. The real-time response here is an approximation. Standing water comes from the separate rainfall calculation.

## Chips and needles

The [gravel generator](../src/geometry/litter/pebble.rs) intersects fracture planes in a normalized volume, clips a second bevel around larger stones and orders the surviving corners on each face. Sharp caps split the shading normals at their edges. The material evaluates mineral bands and fine grains in three dimensions. A surface gradient turns their height into normal detail, including along the steep cut walls.

[Needle litter](../src/geometry/litter/needle.rs) has a bent spine, rolled cross section and tapered tip. Two needles can share one base. The lowest edge of each group defines its initial contact before displacement and soil pressure. Coarser levels reconnect existing vertices. The most distant mesh retains the primary blade of each pair. Neither family creates independent rigid bodies.

[Studio samples](../src/editor/gallery/litter.rs) use the same generators as placed models. A single temporary mesh supplies every detail level. The renderer reuses temporary mesh slots on later edits. The preview scales the shadow range with the subject and retains the chosen level of detail in its shadow.

## Leaf silhouettes at different distances

The [hazel cooker](../tools/broadleaf.py) follows each connected island of the [CC0 source model](https://polyhaven.com/a/tree_small_02). Single leaves become small quads. Sprays with several leaves use bent grids. Weighted local planes initialize the corners, then a least-squares fit minimizes error at the original vertices using the same triangle interpolation as the GPU. The 112,142-triangle leaf mesh fits 1,612,442 source vertices with 2.68 mm RMS error at unit scale. That figure measures positions in UV space mapped back to the model. It excludes the tiny woody junctions and gives no estimate of image or lighting error.

The [silhouette baker](../src/assets/coverage.rs) rasterizes the original triangles in texture space with sixteen subpixel samples per texel. Repeated islands share coverage. The two alternate index buffers retain complete leaves. They reuse the corners and omit interior folds as the projected size falls. The branch and trunk meshes use ordinary geometric simplification.

At smaller texture sizes, empty pixels outside a leaf can darken its edges. The [mipmap builder](../src/render/texture.rs) weights color by visible area and pushes the nearest populated parent value into empty texels. It stores straight color and retains a separate area estimate for subsequent reductions, so adjusting cutout coverage does not inflate the color weights. A separate opacity map also guides normal and material filtering. The BC7 cache key includes the mask whenever it changes the result.

In a [mature evergreen](../src/geometry/redwood/crown.rs) or [snag](../src/geometry/redwood/snag.rs) the generator grows a curved leader, then lateral shoots, then smaller forks. Each has an independent seed. A [sweep](../src/geometry/redwood/sweep.rs) carries a local frame along the stem, so its bark texture advances by the distance along the curve. The far index buffers keep the vertices where needles attach. The finest strokes use crossed strips at distance, and a needle cluster drops from eight triangles to three and finally two. The attachment vertex survives every change in detail.

The generator stores flexibility as a negative vertex alpha, where −1 is fixed and −2 moves with the full wind. The vertex shader passes opaque white alpha on to the material and leaves the scanned cutout intact. The current pose, previous pose for motion vectors and the shadow pass use the same displacement. Materials on glTF models keep the usual zero-to-one vertex alpha.

On a redwood, four vertices follow each [bark plate](../src/geometry/redwood/plates.rs) around a ring. The plate narrows and meanders with height. A portion of the bark UVs follows the measured circumference at the roots. Both sides of the seam share a position and a tangent frame. Old limbs and their [branch collars](../src/geometry/redwood/stubs.rs) attach to the displaced trunk triangles using barycentric coordinates. The silhouette, cast shadow and mesh scatter all use that geometry.

## Thin surfaces

The [material importer](../src/assets/transmission.rs) reads the factors, textures and common UV transform in [KHR_materials_diffuse_transmission](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_materials_diffuse_transmission). One filtered array stores an sRGB color and a separate linear weight. Opacity remains a property of the base texture. Canopy uses a scanned [periwinkle light filter](https://polyhaven.com/a/periwinkle_plant) for this path. Other leaf cards approximate a wider forward lobe from their reflected color. Both turn the shading normal toward the visible face.

The deferred pass partitions diffuse response by the filtered amount. It evaluates irradiance on the opposite hemisphere for the transmitted contribution and retains the reflection lobe. This models thin sheets. It does not trace interior paths, refract a background or cast colored shadows. The weight has seven bits. An instance uses its existing spare word for the uniform filter and amount. A non-emissive sheet stores per-pixel color using negative RGB in the lighting attachment, distinct from the negative red channel used by terrain. For surfaces that also glow, each finite half channel carries one of 128 square-root filter values and one of 240 logarithmic emission values. The [material probe](../src/render/inspect.rs) decodes both. Ordinary surfaces keep the existing half precision and the pass uses the same number of color targets.

## Canopy projection

Studio resolves the terrain up to the requested layer and generates the same seeded source placements used by the scene. It samples the rest pose of the highest detail mesh. Variant selection, material slots, cutout alpha, nonuniform scale and wind drift all affect projected area. This is a static density estimate. Overlapping leaves accumulate, including leaves hidden by other foliage. Use the renderer's shadows for dynamic visibility.

Litter uses triangle area in world space. Shade uses the absolute dot product of the oriented area with (drift X, −1, drift Z), giving projected area on a horizontal receiver. Small leaves contribute at their centres. Larger triangles distribute samples over the surface to preserve holes. Drift follows the drop to the terrain, and a blurred pyramid spreads deposits by fall distance. Contributions that land outside the map disappear.

A raw map stores area per square metre `a` as `a / (1 + a)` in a single 16-bit channel. At field build, the engine decodes the map and applies `1 − exp(−density × a)`, then levels, inversion, masks and paint. The player reads the asset without reprojecting the forest. **Export 16-bit mask** in Studio writes the final coverage. Use this version for the linear **Image** domain.

## Mesh contact and live terrain editing

A footprint references a scene id. Studio resolves the parent's transform, active children, selected variants and opaque rest geometry. Outline mode projects triangle interiors and edges. Contact mode clips each face against the vertical prisms of the two terrain triangles in every overlapping cell, then against both vertical tolerance limits around each sloped floor. This preserves small contacts that would disappear if only vertices were tested. A bounding volume tree finds distances to the projected polygons at terrain vertices. A very thin mark still needs a feather wide enough to reach the sampling grid.

The input is the collision height field up through the preceding layer. Shader displacement, animated vertices and moving gameplay objects do not write back into the terrain. A change to an earlier layer, a referenced transform or a sculpt stroke invalidates dependent results. Studio retains one restart point with the incoming samples and pond state. The active distance field can survive a change in edge softness. A final-layer material or wetness adjustment can reuse the existing placements. Different stands are built independently before resolving their mesh attachments.

Run `cargo run --release --example authoring -- projects/Stillwater/Canopy.dream 25 feather 14` to time preparing scene resources and waiting for queued GPU work after each edit. Substitute `height`, `material` or `tint` to exercise other controls. The first edit includes setting up the restart point. These timings exclude drawing the viewport and the UI.

[EA's description of procedural terrain editing](https://www.ea.com/news/procedural-terrain-in-ea-sports-pga-tour) describes changing the terrain around objects as artists move them. The geometry and caching algorithms here are Dreamlight's own.

## Rain and soil

The [erosion solver](../src/terrain/erosion.rs) advances water, suspended soil and bed height on the physical terrain grid. Rain falls within a layer's mask. Water follows the gradient of the water surface toward up to eight neighbors. Local slope and flow determine carrying capacity. The four underlying terrain material weights determine resistance to cutting. A cell with limited space left to receive sediment passes that limit back to the incoming flows. Excess soil settles upstream. Infiltration removes water alone, and all remaining sediment settles at the end.

Brush boundaries are closed and cells update from a shared time slice. The volume readout sums net cut and fill over full grid cells. These are authoring approximations inspired by [interactive hydraulic erosion research](https://cs.purdue.edu/homes/bbenes/papers/Stava08SCA.pdf). A cycle has no calibrated duration. The signed sum from all preceding erosion operations drives later masks. The shader uses the first 50 mm in each direction to vary surface roughness, grain and cavity fill. The surface sampler reports the full change.

## Rainwater and shorelines

The [retention solver](../src/terrain/retention.rs) estimates still water after rainfall using the depression hierarchy described in [Fill–Spill–Merge](https://esurf.copernicus.org/articles/9/105/2021/). It walks the collision mesh in elevation order, using the same diagonal on each quad. Rain is weighted by the current mask and reduced by material absorption. A basin has to fill before it sends excess to its neighbor. Once they both reach the saddle they rise together. Excess reaching the perimeter leaves the map. Later sculpting redistributes the stored water. The volume report uses discrete terrain samples. Resolution affects capacity, narrow drainage paths and the shoreline.

The CPU stores a water level and depth per sample. A level stays horizontal at a sloping bank. The renderer [merges the interiors into strips](../src/render/world/landscape.rs) while retaining the shoreline triangles. A single instanced draw tests the water against the actual displaced depth. Stones, blades and the raised rims of boot prints can break the surface. Thickness affects transmission and the viewing angle controls the reflection. A recorded foot contact emits a short wave with speed estimated from the depth. Seeking a shot reconstructs the eight most recent wet contacts from a bounded history.

A [seeded drop schedule](../src/terrain/drops.rs) uses gravity, release speed and distance to the surface to time each impact. The particle pass evaluates the fall and the secondary spray analytically. The audio mixer looks up the same collision in a half-open time range and places the sound at the waterline. The solver treats a nozzle as stationary for the duration of a fall. Animated nozzles move the stream with them.

Only changes to the authored terrain update the underlying basins. Rain in the atmosphere adds surface ripples. Neither the weather animation nor boot prints add or remove volume. Screen reflections are limited by what the camera can see. The surface falls back to the sky when a ray misses.

## From a scan to a surface

The four material slots combine color, tangent normals, roughness, occlusion, metallic and height data. Color is interpreted in sRGB. Data channels stay linear. [Scan calibration](../src/terrain/calibration.rs) fits gradients of a height image to the paired normal field at the authored tile scale. This gives a starting amplitude in metres. Scans can disagree because of baked noise, filtering or missing high frequencies. Inspect the fit and adjust individual layers.

**Grain source** decouples the small features from the larger stones and leaves. The [texture loader](../src/render/texture.rs) packs normal XY, relative brightness with a cavity accent, and roughness into one linear texture up to 1024 pixels on the long edge. A square 1K scan uses 5.33 MiB with mipmaps. The renderer reuses a spare terrain binding and keeps the larger arrays when the grain source changes. A rotated world-space sample reorients detail onto the existing normal. The per-layer weights control its strength. As the pixel footprint grows, filtering and a smooth fade suppress unresolved detail.

**Exposed banks** blends projections from the two vertical planes on steep faces. The shader resolves gradients in the local tangent frame so lighting follows the face. The **TerrainLayers** view exposes the resulting weights after relief transitions, side projection and soil coating. With this view selected, the material probe returns both the physical field weights in `ground.layers` and rendered coverage in `ground.rendered`. The latter can sum to less than one on partially coated props.

[Adaptive terrain](../src/render/world/landscape.rs) splits the near surface into eight-cell tiles. Five refinement steps turn the 132 m by 512 cell Canopy surface into a finest grid spacing of about 8 mm. Only the close area reaches this spacing. Vertex collapse at shared borders and common world sampling keep adjacent grids connected. Each shadow cascade limits refinement to the footprint of its own texels.

The [geometry shader](../shaders/geometry.wgsl) evaluates displacement and surface shading. Settled, draped and embedded geometry can follow the ground. A separate blend width carries the underlying material onto props at contact. It changes albedo, normal, roughness and occlusion while preserving picking. The **GroundBlend** diagnostic isolates this contribution. The controller collides with the physical terrain and colliders. Fine material relief and track details are visual.

## Worn coatings

Sedge uses [layered paint](../shaders/geometry.wgsl) on its metal housings and a separate rubber profile around the joints. The paint receives a signed curvature estimate from the change in geometric normals over the surface. The inverse tangent metric removes foreshortening. Convex areas favor exposed material and concave areas favor retained soil. Packed occlusion and the brightest vertex color channel also feed retention. On Sedge, [the prop builder](../tools/build_props.py) samples short hemisphere rays and writes ambient occlusion to vertex colors. Deeply tinted vertex paint can also darken this mask.

The noise field and scratch positions use undeformed coordinates. The camera footprint filters the small grains and determines how much of a subpixel scratch reaches the pixel. The shader calculates a surface gradient from the height of the deposited or missing layer. The resulting normals, albedo, roughness and metal fraction go through the same lighting pass as the intact finish. Dust responds to the current orientation. These are shading details, with no added collision geometry.

The four scalar weights and base type occupy the 24 filter bits of opaque non-transmitting materials. The upper byte selects transmission when needed. [The packer](../src/render/world.rs) skips blended surfaces, cutouts, unlit slots, emissive sources and thin layers. No additional per-instance storage or object texture is needed. The [Coating view](guide.md#wear-through-paint) writes the masks to a diagnostic attachment for the current frame.

## From a graph to a tile

[Alluvium](../projects/Stillwater/assets/surfaces/Alluvium.dlgraph) combines three input images from the rocky trail scan with two periodic noise fields. A warped cellular field cracks the dried areas. The runoff mask smooths the fissures in low spots, darkens the dirt and pulls roughness toward a water film. The mask and stone tops feed both color and height. Each use of the tile shares the same output maps.

The [compiler](../src/material/compiler.rs) checks links, finds the ancestors of an output and expands subgraphs into one WGSL function. A separate parameter buffer lets an artist change numeric controls while reusing the compute pipeline. The operation set is fixed. Only engine code generates shader expressions. Studio samples 64 × 64 swatches from the active nodes during the preview dispatch. A background worker combines rapid edits while a previous preview runs.

The [baker](../src/material/raster.rs) evaluates in linear light and keeps half-float intermediates. The [second pass](../shaders/surface_finish.wgsl) differences neighboring heights in metres, wrapping across tile boundaries. It tests four opposing pairs of horizons at radii of one to sixteen texels. Opposing slopes cancel on a plane. The result multiplies the supplied occlusion map. The PNGs contain sRGB color, a tangent normal, packed occlusion, roughness and metal, and a separate height map. A connected opacity input also creates an alpha map.

Each graph holds up to 192 nodes. Expansion permits 512 operations, 16 distinct image inputs and 12 nested levels including the root. The baker supports powers of two from 64 to 4096 pixels. It submits large networks in strips. The generated maps live in content-addressed folders under `assets/baked.dlmaps/`. The [publisher](../src/material/files.rs) writes the graph last. A failed bake preserves the previous version. Copy or commit the graph, its inputs and its referenced map folder together. Packaging follows the active references, checks source hashes and omits obsolete bakes. Players sample the resulting maps through the same texture path as imported materials.

## Material compression

The [optional CPU cooker](../src/render/texture/cache.rs) groups textures exactly as the renderer does. It hashes the input bytes for each channel, layer order, quality limit and recipe version. Color mips average in approximate linear light, leaf mips preserve alpha coverage and the extra pixels of partial blocks repeat the edge. [BC7](https://learn.microsoft.com/en-us/windows/win32/direct3d11/bc7-format) stores each 4 × 4 block in 16 bytes. The profiler reports payload size including mip levels and array layers. It excludes driver padding, frame buffers and the sky.

Height errors can shift a parallax intersection by multiple screen pixels. Displacement maps, normals for displaced terrain arrays and the microdetail scan retain their original precision. Each cached array has a checksum. The renderer decodes source images when an array is unavailable, damaged, unsupported or ineligible. The regular packer excludes all caches. The optional cooked package contains only arrays reached from the current project and keeps the original images as a fallback.

## Detail on a supporting object

[Surface placement](../src/terrain/surface.rs) samples triangles in proportion to their transformed area. A nonuniformly scaled mesh has a world-space distribution and inverse-transpose normals. For a population of rocks, the sampler shares one local distribution per variant and accounts for the squared uniform scale of each rock. A second pass applies local slope, elevation, direction, clustering, biome masks and three-dimensional spacing. Each generated host has its own random stream. With density placement, removing one host preserves the proposals on its neighbors. Hard spacing still applies across touching hosts.

The engine tests at most 1.4 million candidates per layer. The inspector reports when it reaches this limit. Physics and navigation reuse the accepted transforms. Headless simulation can build collidable layers from the same source meshes without a graphics device.

[Contact stains](../src/render/world/stains.rs) transfer color, roughness, occlusion and fine relief onto the receiving surface. A sparse grid stores references to the marks overlapping each cell. Eight scales handle radii from 1 mm to 4 m. The fragment shader verifies both the object and the generated instance, then resolves the strongest overlap. The lookup examines up to 96 references per bucket to bound the cost of dense overlaps. Marks persist when a small mesh is culled by distance and disappear when the layer is hidden or the corresponding instance is removed. **F2** shows the table's GPU memory use.

## Projected materials

The [decal pass](../src/render/decal.rs) runs between visibility and lighting. It clips every box against the near plane, including when the camera sits inside it. Each screen tile keeps an ordered list of intersecting boxes. Consecutive marks using the same material array blend at full precision in one shader invocation. A tile starts a new pass when it needs a different array. Scene order breaks ties between equal draw orders. The planner merges nearby copy regions, reusing three attachments that are overwritten later in the frame. The profiler counts copied pixels across all layers. Each copied pixel accounts for 20 bytes of material data.

The [fragment shader](../shaders/decal.wgsl) reconstructs position from depth. Shorter one-sided world differences produce a geometric normal for rejecting back faces and explicit texture gradients at ridges. The normal texture adds tangent slopes to the receiver. Its cavities and the incoming height modify the blend threshold. Diffuse color, roughness, metal content, normal and occlusion feed the regular lighting path. Object IDs, motion, emissive light and depth survive. Projection onto a moving parent follows its transform. Skin deformation or a regenerated scatter population can move under a projector.

The **Decals** diagnostic stores a reference to the topmost visible mark in the emission channels. Two exact 11-bit numbers identify a projector and a third carries the blend and opacity. On demand Studio reads one pixel, resolves it to the layer and site and can omit or extract that mark. The usual object ID still refers to the receiver.

A population reuses the terrain or triangle sampler and its persistent site keys. The per-site seed varies the pattern without changing positions. Distance attenuates the last fifth of a population's range. A projected layer can sample an existing terrain texture array by slice. These maps use the same mip levels and compression as the ground. In `bench`, read `decals.mean_visible`, `mean_passes` and `mean_copied_pixels` alongside the geometry timing.

For background see [DICE's material course notes](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/course-notes-moving-frostbite-to-pbr-v32.pdf#page=19) and [Bart Wronski on discontinuities in projected texture gradients](https://bartwronski.com/2015/03/12/fixing-screen-space-deferred-decals/).

## One footfall

1. A [grounded step or landing](../src/runtime/tracks.rs) produces a contact with position, direction, pressure and an imprint profile. Material weights tune the depth and clip choice. The recorder can retain the event on a [timeline](../src/runtime/take.rs).
2. The [pressure rasterizer](../src/terrain/pressure.rs) only touches nearby texels. Pages cover one square metre at 256 samples per axis. Border samples agree in world space. A [sparse cache](../src/render/impressions.rs) keeps the 1 m tiles near the camera. Upon a change it finds the smallest rectangle enclosing the edited stamps, includes a border for slope changes and evaluates all overlapping stamps in order. The atlas can reuse a page after the camera moves away. When it needs more layers a GPU copy keeps the existing pages intact. The original marks remain available to reconstruct evicted pages.
3. The shader displaces the soil, compresses the existing grain and changes the surface response. **Pressure** shows the pressure, depression and displaced rim. Scrubbing a take backward restores earlier ground states.

## Fitting a walking rig

[Course sampling](../src/walker/course.rs) maps time to distance on a centripetal spline. A distance table separates travel speed from the spacing of the waypoints. Each leg selects a fixed stance station, evaluates the ground under its pad and keeps this world-space target through the support interval. The [solver](../src/walker/ik.rs) computes a bend in the plane defined by the leg pole, preserves link lengths and propagates the resulting joint transforms to attached pieces. The renderer keeps the preceding pose for motion vectors. The [contact scheduler](../src/walker/contacts.rs) inverts the motion curve at the transition to stance so camera seeks and frame rate changes preserve landing times.

The chassis follows a broad patch of ground. The kinematic leg solver samples the pad center, six blocks and the gaps between them. With settlement at zero it uses the collision triangles. Give a rigid pad some settlement and [the bearing calculation](../src/terrain/crust.rs) includes the rounded control patch and centimetre-scale soil aggregates. It fits the slope using opposing samples. High points take the initial load, then support spreads across the pad as surface material compresses. Wet soil allows more settlement. This approximation keeps a planted joint independent of camera distance. It does not model joint torque.

A landing stores the sloping plane of the sole in the imprint. A second two-channel page layer holds signed elevation relative to the base triangles and coverage. It is allocated only for loaded pads. Shading and the printed tread still use the pressure field. The vertex pass can compress high spots, but caps local fill at two millimetres so a rigid pad can bridge a hollow. The nearest loaded rig also attracts finer terrain triangles while it is close to the camera. The same collapse rule applies across neighboring tiles.

There are two separate checks. `gait` compares the solved bones to their requested placements. `max_center_gap` includes hollows under a pad that touches at an edge. [Footing](../src/walker/footing.rs) projects the underside of the rigid tip mesh through a 65 × 65 grid. A [GPU probe](../shaders/ground_probe.wgsl) follows the visible terrain lattice, its collapsed edges and the same triangle diagonal as the geometry pass. It samples the actual filtered relief and pressure pages. The smallest vertical gap is signed. A negative value is penetration. The editor rechecks when the camera or pose settles. The CLI uses a following camera and samples each new stance once. These measurements exclude other meshes such as a fallen branch, and the sampled grid may miss features narrower than its spacing.

The glTF example can be rebuilt with [Blender](../tools/build_sedge.py). Run `cargo run --release --example sedge` to generate the scene from the editable Canopy project, then `cargo run --release --example field_test` to record its controller test. The scene generator checks support and reach before it writes.

## Contact with undergrowth

Interactive control uses a [fixed-step motor](../src/walker/drive.rs). Only airborne soles can retarget. Cadence follows both translation and the distance the outside foot travels during a turn. The [camera arm](../src/runtime/pilot.rs) checks the terrain profile and sweeps a sphere through the physics scene, excluding the pilot's own collider. A rapid inward response and a slower return keep the lens out of walls. The body solves terrain height separately from horizontal contact with props. Walking across a freestanding platform requires an authored surface under the feet.

The [player path](../src/passage.rs) retains 0.6 seconds at 60 simulation steps per second. Six samples define a series of swept capsules whose influence fades with age. A seek in either direction reconstructs all six from the eye track. Teleports reset the live path. Nearby objects with a plant volume can also exert pressure. Together these sources use at most twelve zones.

The [stem solver](../src/render/plants.rs) rejects distant cells and evaluates each nearby flexible instance at its root. The response depends on distance, path direction and material flexibility. Each affected instance carries two displacement vectors in the unused bottom rows of its current and previous affine matrices. Unaffected scatter stays in the resident buffer. Picking and material inspection keep the same source IDs for either case.

Vertex displacement ramps up from the root and eases into a 42 cm bound. The derivative transforms the shading basis. Camera, shadow and velocity passes sample the same deformation, and visibility bounds expand with the moving stems. **PlantMotion** separates material flexibility from actual movement. The response is a visual deformation. Collision shapes do not move with the leaves.

## Volumetric light

The [air pass](../shaders/air.wgsl) uses a perspective grid, following the shared participating medium approach in [Hillaire’s SIGGRAPH presentation](https://advances.realtimerendering.com/s2015/). Slices are quadratic in forward depth. The near slices are shorter, and the integration scales the physical path length for oblique rays. The [renderer](../src/render/air.rs) allocates three RGBA16F volumes only while the effect is in use. At 1920 × 1080 High, two 240 × 135 × 72 scattering grids and a 240 × 135 × 73 integrated grid use about 53.6 MiB.

Each cell accumulates extinction and tinted in-scattering from the global height profile and overlapping local shapes. A multiplicative clearing applies after the additive layers. Sunlight uses the cascaded maps and an anisotropic phase function. Point and spot lights have finite ranges and no shadow maps. Trilinear, world-space noise drifts in metres per second. Temporal filtering reprojects the previous cell center and reduces history weight when density changes. Camera cuts, changes to local shapes and changes to the sky and fog settings invalidate reuse.

A second compute pass walks each column once and accumulates scattered light and transmittance at the slice boundaries. One lookup at the surface depth resolves the contribution to opaque geometry, sky, glass, water and particles. The grid ends at the specified range and uses up to 32 nearby volumes. Small sharp lights, dense animated volumes and fine shadow gaps can alias. With 3D lighting off and no active mist, the renderer uses analytic height fog and screen-space sun shafts. Diffuse and reflection bakes skip the grid.

## Light and motion

The renderer uses a deferred material pass, direct sun, three cascaded shadow maps, local lights, image-based lighting and [atmospheric scattering](../shaders/lighting.wgsl). For indirect lighting the [baker](../src/render/volume.rs) renders six HDR faces per probe. Low-order directional coefficients store one diffuse bounce separately from sky visibility. Bakes are files referenced by the scene. Rebake after material, structure or lighting changes. Very narrow spaces can still exhibit light leaks.

Each [shadow caster volume](../src/render/world/frustum.rs) sweeps the camera’s receiver region toward the sun. This rejects objects that cannot shadow anything in view while retaining off-camera trees whose shadows cross the trail. It includes the soft-shadow filter radius, camera jitter and the movement allowed during cache reuse. A turn, lens change or moving caster can force a refresh. Probe cameras share unrestricted maps between faces.

For a moving rigid walker, each cached cascade can redraw a [rectangle](../src/render/shadow_window.rs) around the old and new poses. A scissored depth clear exposes previously hidden surfaces. A cropped culling volume admits every layer of occluders in that rectangle. Rasterization still uses the last full cascade matrix. Movement beyond a quarter of the texture, incompatible rigs, lighting changes and camera cuts use a full refresh. The wind cadence remains independent of local updates. A new impression, a moved pad or a stroke erased from the middle of a trail also contributes to this rectangle. The [pressure bounds](../src/render/world/pressure.rs) include the affected ground grid and the extents of planted and draped objects on it. Changes to the soil response, sculpting and dynamic contact geometry without spatial bounds use a full refresh. A replay trace reports `partial` (local refreshes), `shadow_pixels` (depth area) and `soil_texels` (track data uploaded) on every frame.

On High and Ultra, **Screen-space bounce** traces nearby direct and emissive radiance in the deferred buffers. Each half-resolution sample estimates the geometric normal from adjacent depths. The shader walks through two or three slices of the hemisphere from near to far in the image plane. A bit per angular sector records coverage, so a new surface can add light through a gap in another surface. The projected sector widths approximate cosine weighting. Foliage has a thin depth extent. Visibility, light scattering and colored bounce share a depth-aware reconstruction filter. This is an approximation based on [Therrien, Levesque and Gilet’s visibility bitmask](https://arxiv.org/abs/2301.11376). It omits hidden surfaces, local point lights and light arriving from outside the frame. High gains can expose noise or add energy already represented by the light field.

[Sky filtering](../src/render/texture/sky.rs) runs when the HDR panorama loads. A [compute pass](../shaders/sky_filter.wgsl) weights texels by solid angle, then integrates progressively broader GGX distributions. The unfiltered level stays sharp for the visible sky. Each sample carries the fraction above the horizon so a change to the ground color still reaches rough reflections immediately. The reflection direction moves toward the surface normal as roughness increases, following [DICE's discussion of dominant directions](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/course-notes-moving-frostbite-to-pbr-v32.pdf#page=70). The angular filter represents distant light and lacks local occluders.

For glossy reflections each [local capture](../src/render/reflections.rs) stores six world-aligned HDR faces. The baker importance-samples the GGX distribution at each roughness level with a source mip chosen from the sample footprint. Artists can move the capture before baking and resize the projection box afterward. The shader intersects a reflected ray with the box, looks up that direction from the center, then fades to neighboring captures or the sky. It approximates complex room shapes and retains the lighting at bake time. A moving object can receive these reflections. Its own appearance in other objects’ captures is omitted.

The forward pass blends translucent shells in linear light. It sorts instances back to front, draws both sides in order, and resolves the nearest visible layer for motion vectors, depth of field and picking. The glass shader uses angle-dependent Fresnel reflection, tint, absorption and weathering. The implementation has no refractive ray tracing, caustics or transparent shadowing. Intersecting or concave surfaces can produce sorting errors.

[Color grading](../src/grade.rs) operates on sRGB display values after tone mapping, color balance and vignetting. The master curve runs on each channel, then the channel curves run independently. A shape-preserving cubic interpolant passes through the handles. Imported tables follow [Adobe Cube LUT 1.0](https://kono.phpage.fr/images/a/a1/Adobe-cube-lut-specification-1.0.pdf#page=13) with red changing fastest. Studio accepts one 1D table with up to 65,536 rows or one 3D table up to 65 samples per side, including input domains. The renderer combines these operations into a 33³ half-float volume on edit, then performs one trilinear lookup per pixel. Very narrow transitions can soften at this resolution. The renderer bypasses grading for diagnostics and light captures.

Temporal accumulation uses subpixel camera jitter, previous transforms and a history reset on cuts. A still defaults to 16 samples when temporal filtering is active. Movie export and interactive rendering advance time. Pass `--samples 1` to look at the first, unaccumulated frame. Do not estimate play speed from a still capture, which includes loading and image encoding.

## Local exposure

The [exposure meter](../src/render/exposure.rs) retains a log luminance sample in the spare channel of each half-resolution bloom pixel. On a 16∶9 frame it measures roughly 60 × 34 tiles, each with 24 bins from −12 to +11 stops relative to a unit of exposed linear light. Each sample contributes a count and a first moment to adjacent bins. The [compute kernels](../shaders/exposure.wgsl) reduce them with workgroup-local integer atomics. A range filter and separable spatial blur leave the two values independent through the final trilinear lookup.

The tone pass divides the moments by the interpolated weight and mixes in a wider spatial average. Sparse bins fall back to that average. Blending a wide blur with a bilateral estimate follows the discussion of ringing in [Jasmin Patry’s SIGGRAPH presentation](https://advances.realtimerendering.com/s2021/jpatry_advances2021/index.html). A smooth curve limits the correction around 18 percent gray. The fine contrast term uses the residual around the edge-aware estimate. The result is applied to the HDR color before tone mapping and color grading. The exposure field is spatial and has no history, CPU readback or impact on irradiance and reflection bakes. Disabling it skips all three dispatches.

## Visibility

Frustum culling, spatial cells, level of detail and shadow caster rejection run by default. Opaque rock and bark have a separate rendering path so the GPU can discard covered fragments before material evaluation. Transparent and cutout surfaces still use coverage tests.

On Balanced, High and Ultra, a terrain depth pass can avoid expensive shading under vegetation and rocks. The [first pass](../src/render/frame.rs) runs the same invariant vertex shader as the color pass, including geometric displacement and footprints. The renderer draws the remaining opaque geometry and cutouts, then evaluates the ground material at equal depth. Both paths give the terrain priority at exact depth ties. Small probe captures, the Low preset and views with no other geometry draw the terrain directly.

For a comparison, run `bench --sequence 0` and repeat with `--direct-terrain`. Both runs include the real submitted geometry in the reported triangle totals. The `mean_prepass_triangles` field counts the extra work. The same option on `render` lets you compare color, normals or picking IDs. The depth pass and GPU instance rejection work independently.

Enable **Cull hidden detail** in the profiler or pass `--occlusion` to `bench` or `render` to test the [optional depth pass](../shaders/visibility.wgsl). It builds a hierarchy from the **current** view of the terrain and solid occluders. The GPU computes the farthest depth in 4 × 4 and 32 × 32 pixel blocks. Every overlapping block must be nearer than the conservative object bounds to reject a draw instance. Bounds include wind, ground contact and footprint displacement. The pass preserves instance order, material identity and the original depth tie rules. Cameras can cut or resize without invalidating a previous view. The design draws on [hierarchical depth culling](https://advances.realtimerendering.com/s2021/Karis_Nanite_SIGGRAPH_Advances_2021_final.pdf#page=77).

Small batches, unsupported GPUs, thumbnails and lighting bakes use direct draws. The depth pass can cost more than the skipped geometry in open views. Compare the same route and settings with both configurations before enabling it. Geometry counts are pre-occlusion. Where GPU profiling is supported, hidden instance and triangle counters describe the savings separately.

## Fracturing a rigid model

The [fracture tool](../src/fracture.rs) generates an anisotropic Voronoi partition in the unscaled mesh coordinate system. Each cell clips the original triangles using double precision planes and interpolates UVs, shading frames and vertex color. Material boundaries remain independent of welded positions. Each pair of adjacent cells shares a bisecting section. The cutter triangulates closed contours, tracks parity across constrained edges to preserve holes, clips to the shared cell face and emits both orientations of the cut. Labels and other planar shells have zero thickness. Empty and zero-area triangles are excluded.

Game startup shares a prepared fracture and convex shapes across matching props. The runtime transfers the source velocity to each piece, adds impact and radial motion, then recycles the transient geometry slots after the physics bodies expire. Up to 768 fragments can be active. A cut accepts up to 220,000 source triangles and a product of at most 8 million source triangles times requested cells. Use a simpler mesh or reduce the count for larger assets. An unsupported asset uses box debris and adds a diagnostic.

The geometry report is in model space. Surface areas are in square metres for assets authored at metre scale. Signed volume is meaningful for closed, consistently oriented surfaces. Intersecting solids contribute independently to that measure. A convex collision shape can bridge a concavity in the rendered fragment.

## Live shader changes

The [shader set](../src/render/shaders.rs) assembles four WGSL modules from six editable files. Diagnostics translate combined source offsets back to the file and line in Studio. Naga checks each changed module and compares host resource layouts, vertex inputs, render targets and workgroup sizes with the embedded version. Vertex to fragment varyings can change together. The graphics device builds and links candidate pipelines inside a validation scope. Studio swaps them only after the entire set succeeds. A swap resets temporal history, shadow reuse and visibility state. The current world, meshes, texture cache and live particles stay resident. This tool never loads shader programs just because a scene contains WGSL files.

## Reproduce the measurements

Run in the extracted Studio distribution. The CLI in a source build is `target/release/dreamlight.exe`.

```powershell
.\dreamlight-cli.exe bench --quality High --width 1920 --height 1080 --frames 360 --sequence 0 -o ridge.json
.\dreamlight-cli.exe render --sequence 2 --time 7.75 --samples 1 --breakdown cost.json -o trail.png
.\dreamlight-cli.exe render --sequence 2 --time 7.75 --inspect 0.5 0.5 -o inspection.png
.\dreamlight-cli.exe bake --apply
```

The [benchmark](../src/benchmark.rs) warms eight frames, traverses one sequence and waits for the GPU on each frame. The reported wall time includes submission and synchronization. GPU counters measure individual passes where supported. This test excludes asset loading, physics, UI, audio, presentation and image readback. Record the device, driver, resolution, quality, scene revision, camera and frame count with any result. A 60 Hz frame has 16.67 ms for the complete game.

The input replay benchmark includes a fixed simulation step and the game HUD. It warms the renderer without advancing the player and checks the recorded scene state at defined ticks. Camera positions have a 12 cm tolerance. Save files, loading, display presentation and playback on a physical audio device are outside the timed interval. The `--trace` report records CPU submission and GPU completion separately. The CPU and GPU can overlap, so their individual intervals cannot simply be added.

## Research background

- Johan Andersson's [Terrain Rendering in Frostbite](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/chapter5-andersson-terrain-rendering-in-frostbite.pdf#page=19) describes generating undergrowth from terrain material masks and jittered placements. The [material editor discussion](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/chapter5-andersson-terrain-rendering-in-frostbite.pdf#page=5) covers shader graphs and reusable subgraphs.
- [Terrain in Battlefield 3](https://www.gamedevs.org/uploads/battlefield-3-terrain.pdf#page=20) shows the relationship between density, terrain data and placement. [Frostbite's procedural authoring presentation](https://gdcvault.com/play/1029086/) discusses coupled shape, material and placement layers.
- [Brown and Hamilton's Battlefront presentation](https://media.gdcvault.com/gdc2016/Presentations/Brown_Kenneth_Hamilton_Andrew_PhotogrammetryStarWars.pdf#page=108) illustrates the blend of scans, hand work and world-space terrain projection at asset boundaries.
- [Moving Frostbite to PBR](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/course-notes-moving-frostbite-to-pbr-v2.pdf#page=11) discusses material response, physical units and diffuse models. Studio exposes both Lambert and Burley diffuse shading for inspection.

These are public design references. Dreamlight uses its own code, data formats and original scene. The references do not establish what percentage of any single image was generated procedurally.
