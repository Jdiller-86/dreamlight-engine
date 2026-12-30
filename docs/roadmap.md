# Dreamlight work queue

[Alpha 1](https://github.com/Jdiller-86/dreamlight-engine/releases/tag/v0.1.0-alpha.1) is the published build. The Alpha 2 project addresses the visual review below. Further engine work is paused after this pass.

## Canopy visual review

The timestamps refer to the 29 December Alpha 1 recording. The playable survey now runs from the trailhead to the cable station. Studio retains free camera access to the slopes and canopy.

1. [x] **Sunlight in mist** (00:09.47–00:09.83 and 00:35–00:41). Sample sunlight on an unjittered volume grid, filter between columns and reproject the light. A [GPU test](../tests/air.rs) checks both local stability and the contrast between shafts and shadow.
2. [x] **Exposed banks** (01:04–01:17). Extend soil, talus, leaf litter, young firs, shrubs and ferns up the slope. Retain an opening around the cable. Check the ridge from both sides and along the departure camera path.
3. [x] **Breakup during turns** (00:21–00:24 and 00:54–00:56). Limit history under rotation and where nearer silhouettes reveal new ground. Compare raw frames with H.264 at the recording’s approximate bitrate. Compression still causes visible blocks during rapid turns.
4. [x] **Bright leaves and highlights** (00:17–00:19 and 00:37–00:41). Reconstruct at the pixel center, keep stable leaf coverage and use the previous wind pose and scale for motion. Check slow pans and stationary holds with and without wind.
5. [x] **Glossy distant soil** (01:16 and 01:26–01:29). Separate wet soil from standing water, vary exposed material by slope and drainage, and break up the rounded banks. Check the ground from above and from the trail.
6. [x] **Vegetation boundaries** (01:04 and 01:18). Layer placement masks across the old boundary. Taper low growth at the edge of its draw range. Inspect both directions on foot and from above.
7. [x] **Tree quality and root contact** (01:05–01:11). Vary the leaders, branch tiers, split bark, scars, broken limbs and toe shapes. Fit the base and attached growth to the slope. Circle the uphill and downhill sides, then look through the crowns against the sun.

### Motion and contact checks

At 00:40.73–00:41.37, the median brightness range of 12 × 12 pixel patches across 20 frames of the recording was **6.45 in the sunbeam and 1.53 on the cable car** on a 0–255 scale. The mean across the whole beam varied by only 1.08. This pointed to local flicker. The compressed recording alone could not isolate the cause.

In direct 2560 × 1368 captures of the departure view on High, replacing the shaders on the original scene reduced the median patch range from **11.96 to 0.72** with wind enabled. The revised forest measured **0.55** with wind and **0.26** with wind paused. The wind-on measurements on Low, Balanced and Ultra were 2.01, 0.65 and 0.66. The scene and lighting changed in the forest pass, so use the original-scene pair to isolate the shader change.

The [route tests](../tests/canopy.rs) exercise sprinting, jumping, turning, the flight key and Sedge’s orbit. The three instrument stands use adjustable legs in both the `Survey relay.prefab` asset and the generated scene. Across four quality presets the largest measured clearance or penetration of any of the nine feet was 0.97 mm.

## Continue after the visual fixes

1. **Add survey stand controls to Studio.** Expose travel, swivel, settling and individual contact readouts. Flag a leg that cannot reach. Keep the 3 mm contact check on all four presets.
2. **Finish the dirt and trail pass.** Keep gravel, shale chips, needles and compacted fines where the path clears larger plants. Preserve painted exclusions and individually removed objects. Tune variation by slope, runoff, canopy and traffic. Compare the same stations from eye level and close to the ground, in daylight, wet conditions and lamplight. Check moving footage for repetition, shimmer, popping, floating litter and sliding tracks. Verify an artist can change a rule, undo it, save and reload.
3. **Establish a performance baseline.** Replay Canopy, Sedge and Night shift at 1080p High without capture overhead. Record hardware, frame-time percentiles, frames above 16.67 ms and memory peaks. Investigate the dusk shadow spikes first. Keep captures and performance runs separate. A 60 fps average alone can hide interruptions.

## Scale the world and the tools

4. **Stream the world in regions.** Start with a traversal test larger than the resident memory budget. Add asynchronous loading, distant proxies, texture and mesh budgets, eviction and instrumentation. Keep collision, scatter, lighting and edits continuous across borders. Test quick reversals, teleports and returning to an edited region. [DICE terrain and virtual texturing](https://gdcvault.com/play/1015414/Terrain-in-Battlefield-3-A)
5. **Make content builds incremental.** Track source dependencies, settings and tool versions. Rebuild only affected cells, materials, probes and packages. Demonstrate unchanged, one-asset and clean builds producing equivalent playable output. Add shared build caching after local invalidation is reliable. [DICE pipeline caching](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/scaling-the-pipeline.pdf#page=25)
6. **Build a distinct second landscape.** Proposed test scene is an alpine valley with exposed rock, snow, running water and long sightlines. Add reusable spline and terrain layers for paths, banks, drainage and biome transitions. Edit a river or trail in Studio and verify terrain, materials, scatter and collision update together. Ship a playable objective that crosses region boundaries. [EA procedural terrain tools](https://gdcvault.com/play/1029086/)
7. **Improve outdoor light and weather.** Connect evolving sky, cloud shadows, precipitation, runoff, wetness, exposure, reflections and indirect light. Check the same route through a weather change and from shelter into daylight. Measure cost and temporal stability at each quality level. [Frostbite atmosphere](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/s2016-pbs-frostbite-sky-clouds-new.pdf) and [dynamic indirect light](https://advances.realtimerendering.com/s2024/content/EA-GIBS2/Apers_Advances-s2024_Shipping-Dynamic-GI.pdf)

## Stable release checklist

- [ ] Recheck all seven [Canopy visual defects](#canopy-visual-review) in the packaged demo, including the unmarked areas beyond the objective route. Keep the motion comparisons alongside the gameplay results.
- [ ] Run compiler, unit, integration, GPU and content checks. Verify the editor from a clean project through import, edit, undo, save, play and export.
- [ ] Replay each route from packaged content. Check objectives, inputs, audio, restart and return to the menu. Publish screenshots and representative frame-time results with machine and settings.
- [ ] Update the guide, feature limits, notices and licenses. Review the public diff for local files, credentials, private paths and redistribution rights.
- [ ] Build fresh Windows x64 Studio and playable demo archives from the tagged revision, including the optional BC7 build. Extract to clean directories and launch without the checkout or development caches.
- [ ] Publish the GitHub release with checksums and release notes. Download anonymously, verify hashes and repeat launch and replay checks.

## Broader engine gaps

These are longer-term workstreams. The public material describes different games and generations. It cannot establish a complete inventory of EA's internal tools or a percentage of parity. Each row gives a practical demonstration of progress.

| Area | Current starting point | Next demonstration |
| --- | --- | --- |
| Characters | Skeletal clips, blending and procedural leg placement | State graphs, retargeting and root motion on two rigs, then facial animation, skin, cloth and [hair](https://www.ea.com/frostbite/news/frostbite-hair-rendering-and-simulation). |
| Destruction | Rigid bodies and individual fractured props | Remove structural supports progressively, update debris, paths and collision, then save and reload the damaged scene. |
| Vehicles and AI | Piloted walking rig, grid navigation and steering | Drive a suspension vehicle on changing surfaces. Have groups of agents replan around it and a blocked route. |
| Multiplayer | Local simulation and recorded input | Run a dedicated authoritative server with two clients. Verify prediction, correction, lag compensation, late join and shared damage under simulated packet loss. |
| VFX and audio | Emitters, event cues and spatial playback | Author a linked impact effect and sound in Studio. Test [GPU effect graphs](https://gdcvault.com/play/1025132/), voice budgets, occlusion and room transitions. |
| Gameplay, cinematics and UI | Rule graphs, scripts, sequences and demo menus | Debug a live graph, edit reusable UI, preview dialogue and camera cuts, then interrupt and resume a [cinematic](https://www.ea.com/games/battlefield/news/9-things-learned-while-building-frostbites-cinematic-tools) in play. |
| Production and platforms | Local editor, linked prefabs, asset cooking, profiling and Windows packaging | Merge two artists' independent changes, diagnose a dependency conflict and reproduce a build on another machine. Test additional hardware and platforms before claiming support. |

The [EA engine overview](https://www.ea.com/frostbite/engine) sets the broad comparison. For the forest specifically, compare art direction, real-world scale, scanned surface detail, lighting and placement as well as renderer features. The [Battlefront art presentation](https://media.gdcvault.com/gdc2016/Presentations/Brown_Kenneth_Hamilton_Andrew_PhotogrammetryStarWars.pdf#page=108) illustrates how these parts work together.
