# Dreamlight Engine

Dreamlight is an open 3D engine for building and playing detailed outdoor scenes. The editor, game player, scene compiler and camera tools share a native Rust and WGSL renderer. Projects work offline and keep their source assets beside readable scene files.

![Canopy, rendered by Dreamlight. Three survey relays lead up a redwood trail to a cable car.](docs/canopy.png)

[Download Alpha 2 for Windows](https://github.com/Jdiller-86/dreamlight-engine/releases/tag/v0.1.0-alpha.2) · [First project](docs/guide.md) · [Rendering notes](docs/rendering.md) · [Roadmap](docs/roadmap.md) · [MIT license](LICENSE)

## Play Canopy

Alpha 2 adds a marked trail, route guidance and an ending for each trip. Choose the [standalone demo](https://github.com/Jdiller-86/dreamlight-engine/releases/download/v0.1.0-alpha.2/Canopy-0.1.0-alpha.2-windows-x64.zip) to play or [Dreamlight Studio](https://github.com/Jdiller-86/dreamlight-engine/releases/download/v0.1.0-alpha.2/Dreamlight-Studio-0.1.0-alpha.2-windows-x64.zip) to edit the forest.

Choose **Walk the ridge** to reconnect a cable car station or **Pilot Sedge** to drive a six-legged survey rig. **[Night shift](docs/guide.md#relight-a-scene)** takes the same survey into dusk. Use the mouse or the arrow keys and **Enter**. **Esc** pauses the game. Switch routes from **Start screen** or choose **Settings** to change graphics, volume and mouse controls.

- For the standalone Windows build, extract the whole Canopy archive and start `Canopy.exe`. Keep the adjacent `Canopy.dlpak` with it.
- For editing, extract the Studio archive to a writable folder, start `Dreamlight.exe` and press **F5**. **Esc** returns to the editor. Select **Player & camera → Start screen → Preview** to [edit and test the menu](docs/guide.md#build-a-start-screen).
- On foot, follow the trail uphill. Aim at each blue relay lens and press **E** when prompted. Look behind you on soft ground to see your tracks.
- Move with **WASD**, look with the mouse, sprint with **Shift** and jump with **Space**. Press **R** to respawn. An arrow points to a missed relay when it leaves your view. **Enter** skips the departure shot.
- The trailhead and guard cables mark the survey route. After the last objective, choose the next trip, play again or return to the start screen. Use the Studio camera to explore beyond the trail.

## Meet Sedge

Select **Pilot Sedge** or open [Sedge.dream](projects/Stillwater/Sedge.dream) in Studio and press **F5**. The field sampler makes its way down the trail. Look at the chassis when it arrives and press **E** to pilot it. Use **WASD** to steer through the three survey loops, **Shift** to accelerate and the mouse to orbit. **R** returns to the link point. Select the machine in Studio and open **Motion** to [edit the path, camera or foot placement](docs/guide.md#animate-a-walking-rig).

![Motion workspace showing the planted and airborne feet on Sedge and its contact timeline](docs/motion.png)

## Inside Studio

![Dreamlight Studio with the Canopy scene and biome authoring tools open](docs/studio.png)

- **Make a landscape.** Sculpt or import a height field, draw a path, paint density, and combine slope, material, drainage and proximity masks. One layer can alter relief, surface weights and several populations of plants or debris. Save tree and litter recipes or promote a single scattered instance to an editable object.
- **[Shape loose material](docs/guide.md#shape-loose-material).** Change the fracture and wear of a stone, curl paired needles or adjust the teeth of a leaf. Compare a single piece or a patch at several detail levels before applying it to the forest.
- **Project a canopy.** Measure the leaves on a tree or a whole forest. Let wind carry the litter onto the terrain, use projected shade to place understory plants or import a grayscale density mask.
- **Erode a trail.** Paint rainfall, tune the resistance of each material and preview cuts and deposits. Use either result to scatter exposed stone, fallen needles or plants.
- **Fill hollows.** Change rainfall and material absorption, inspect the retained depth and use it to drive vegetation or wet soil. Walk through the pools to hear splashes and leave ripples.
- **Part the undergrowth.** Set how much a plant bends. Move the pointer through the scene to test it, attach a pressure volume to a character or record a walk and film it from another angle.
- **Fit terrain to objects.** Use the outline of a rock or the part of a tilted log touching the ground to drive material, height and placement. Move the original and the footprint follows it. Point roots away from the nearest tree or lay debris along a mask edge.
- **Dress a mesh.** Grow moss on a rock field or shelf fungi on tree trunks. Select a material, set the facing direction and let each patch tint the surface beneath it. Save the mesh and its layers together as a prefab.
- **Compare a model.** Turn a mesh under different lighting, scrub its animation clips and check the full, medium and distant versions together. Inspect triangle counts by material.
- **Build a [surface graph](docs/guide.md#make-a-surface-graph).** Blend scans with warped noise, masks and reusable graphs. Inspect a single operation, relight the preview and bake maps for the terrain, a mesh or a decal.
- **Layer a material.** Shift-click to project a decal onto rock, soil or a moving object. Use a terrain mask or a mesh to scatter variations. Set how much collects in cavities or wears off the high points.
- **Check a landing.** Scrub a walking rig to a step, then [inspect the gap under each tread](docs/guide.md#check-a-landing) against the displaced trail. Adjust how far the pad settles into loose soil.
- **Weather a prop.** Expose metal under worn paint, catch soil in recesses and set the amount of scuffing on each material. Inspect the result in motion with [the coating view](docs/guide.md#wear-through-paint).
- **Inspect a surface.** Shift-click the viewport to read the actual material and terrain layers. Tune the physical scale and relief of scans, adjust how soil coats stones, and set the depth and sound of a footfall by material.
- **Backlight a material.** Use separate color, silhouette and transmitted-light maps to shade a leaf, a paper screen or thin cloth. Check the filter and the fraction of light crossing a surface with the pixel inspector.
- **[Save alternate lighting](docs/guide.md#relight-a-scene).** Change the sky, exposure, local lights and reflections from a single file. Offer more than one time of day on the same playable map.
- **Light a scene.** Bake a directional light field and local HDR reflections. Use the mirror view to see which parts of the forest a moving vehicle reflects.
- **Aim a lamp.** Import or [design a beam](docs/guide.md#aim-and-shape-a-lamp), meter it on the ground and check its shadows in the fog.
- **Shape mist.** Place moving banks of fog and clearings. Light the air with the sun, points and spots. Inspect the scattered light and its GPU cost separately.
- **Balance bright and shaded areas.** Meter exposure locally, check where the image changes and tune the shadow lift, highlight recovery and fine contrast.
- **Grade the image.** Shape RGB and individual channel curves against a viewport histogram. Preview the result beside the original, then save a reusable `.cube` color table.
- **Edit shaders live.** Change six WGSL sources in Studio or watch an external folder. Apply a new lighting model, inspect compiler errors and keep the last working renderer on screen.
- **Compare settings.** Render a fixed view across nine combinations of lighting, grading or material controls. Select one to apply both values in a single undoable edit.
- **Break a prop.** Cut a static mesh into seeded cells. Inspect the fit, change the material on exposed faces and step through a physical impact in isolation.
- **[Link prefabs](docs/guide.md#reuse-a-group-without-losing-local-edits).** Place a group of related objects, jump between copies and review a shared change. Reset one override or keep the entire instance independent.
- **Give the scene behavior.** Add collision, lights, emitters, spatial audio, animated glTF models, navigation agents and event rules. Extend individual entities with Rhai scripts. Play operates on a separate simulation copy.
- **Trace game logic.** Drag wires between events and actions. Inspect the conditions that blocked a connection or open a recorded run and follow a fired action back to its rule.
- **Record a take.** Press **F8**, walk the scene and press **Esc**. Edit the camera path and timed foot contacts or replay the recorded controls through physics and game logic. Render PNG frames with WAV audio or encode MP4 using FFmpeg.
- **Find the cost.** Press **F2** for the profiler. Inspect pass timing and per-object geometry costs by detail level and shadow cascade. Sort through the largest material arrays, compress them in the background and compare them with the source images. Build a player folder containing the scene and its reachable assets.

## Build from source

The reference build is Windows x64 with the MSVC toolchain. Install a current stable Rust toolchain and Visual Studio C++ Build Tools with a Windows SDK. Use a modern discrete GPU with current Vulkan or Direct3D 12 drivers. The sample scenes and their assets are in Git. Python, Blender and FFmpeg are optional.

```powershell
git clone https://github.com/Jdiller-86/dreamlight-engine.git
cd dreamlight-engine
cargo build --release --locked --bins
.\target\release\dreamlight.exe check
.\target\release\dreamlight-studio.exe
```

Use release builds for interactive work. To start at a lower rendering cost, pass `--quality Balanced` or `--quality Low` to the Studio executable. If a driver has trouble with Vulkan, start a fresh PowerShell session and set `$env:WGPU_BACKEND = "dx12"` before launching. Data files remain editable in [projects/Stillwater](projects/Stillwater). The scene `Stillwater.dream` explores a wider river landscape.

```powershell
cargo test --release --locked
# Additional rendering and editor tests require a graphics device
cargo test --release --locked --tests -- --ignored --test-threads=1
# Complete all three relays through the controller and verify each checkpoint
.\target\release\dreamlight.exe replay projects/Stillwater/Canopy.dlplay -o report.json
```

To build and verify the Windows distribution archives, run `python tools/release.py` from a clean checkout with Python 3.11 or later. The packager checks the content inventory, launches both apps after extraction, compares all three start screen views and a gameplay frame, then completes both routes and the dusk survey from the packed game. On a BC7-capable GPU, add `--include-bc7` for a second player archive with a lower graphics memory footprint. This edition has a larger download because it retains the original images for compatibility.

## How the ground works

![A low pass over layered soil, roots and loose debris on the Canopy trail](docs/trail.png)

The trail uses material heights, a camera-adaptive mesh, drainage and physical scatter. A boot compresses the same surface the renderer uses for nearby vegetation and rocks. The cut and raised rim change the geometry while the material changes its color, normal and roughness. [Follow one patch of ground from the editor to the GPU](docs/rendering.md).

## Scope and credits

Dreamlight is an early independent engine. It targets small, authored desktop projects. It has no multiplayer replication, console backends, distributed asset farm or large-scale structural collapse simulation. Its visual target draws on public rendering and terrain research, including work by DICE. It has no affiliation with EA or DICE. No visual, feature or performance equivalence with Frostbite has been established.

The code and original sample work are available under the [MIT license](LICENSE). Photogrammetry, materials, models and the HDR sky from [Poly Haven](https://polyhaven.com/license) are CC0. See the [asset inventory](projects/Stillwater/assets/sources.json) for the individual creators, source URLs and hashes. Canopy and Sedge include sound effects generated with OpenAI Sound. Fonts, icons and libraries retain their own licenses. [Third-party notices](tools/notices.py) are generated from the locked dependencies and included with binary distributions.
