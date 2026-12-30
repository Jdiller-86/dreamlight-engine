# Dreamlight work queue

Development paused on 29 December 2026. [Alpha 1](https://github.com/Jdiller-86/dreamlight-engine/releases/tag/v0.1.0-alpha.1) includes Studio, the playable demo, saved lighting setups and Night shift. The source also includes experimental terrain and instrument support. The stock relay scene still needs the adjustable legs enabled.

## Resume with Canopy visual fixes

Development remains paused. When work resumes, address these seven findings from the 29 December Alpha 1 playthrough in order, ahead of the relay work, new landscapes and broader engine features. Timestamps refer to the 1 minute 44 second recording.

### Critical

1. [ ] **Stop the sunlight from boiling in the mist** (00:09.47–00:09.83 and 00:35–00:41). Start with the diagonal shafts left of the cable car. Compare stationary and slowly moving views. Isolate fog sampling, shadow sampling and reuse of previous frames. The shafts should hold their shape and brightness without crawling patches, smeared edges or lost fine detail.
2. [ ] **Finish the terrain beyond the main trail** (01:04–01:17). Follow the uphill path past the last ferns on foot, then inspect the surrounding slopes in flight. Carry soil variation, rock, litter and understory into the exposed areas. Check the view back from the ridge and the slopes visible during the cable car departure. Open ground should reflect the slope and ecology.
3. [ ] **Isolate and resolve image breakup and ghosting during turns** (00:21–00:24 and 00:54–00:56). Capture the same turns directly from the renderer and through video encoding. Check trunks, the relay silhouette and newly revealed ground for trails, speckles and block artifacts. Document which effects come from capture. Verify that the live image stays coherent through the turn and settles immediately afterward.

### High

4. [ ] **Stabilize foliage and bright highlights** (00:17–00:19 and 00:37–00:41). Compare backlit leaves and fern edges with wind paused and enabled. Fine edges should stay readable during slow pans, with highlights following leaf motion and no stray flashes.
5. [ ] **Correct the glossy, lumpy distant ground** (01:16 and 01:26–01:29). Inspect the same slopes from above and at ground level. Check surface roughness, wetness and terrain detail at distance. Dry areas should retain soil structure without repeated rounded mounds or white glints. Preserve reflections in actual pools.
6. [ ] **Remove abrupt vegetation boundaries** (01:04 and 01:18). Cross each transition in both directions, then hold the camera and turn. Check where placement rules end and where distance culling removes plants. Density should taper naturally, with no sudden switch between dense cover and bare soil.
7. [ ] **Vary tree forms and seat roots into slopes** (01:05–01:11). Inspect neighboring silhouettes and circle uphill and downhill trunk bases. Roots should follow the terrain without visible gaps, sharp intersections or repeated identical flares.

### How to verify the fixes

At 00:40.73–00:41.37 the camera was nearly still. Across 20 frames, the median brightness range of 12 × 12 pixel patches was **6.45 in the sunbeam and 1.53 on the cable car** on a 0–255 scale. The beam's average brightness varied by only 1.08. This is evidence of local flicker. The compressed recording alone cannot establish its cause or a universal pass threshold.

Save matching camera paths and compare before and after at normal speed, then step through the problem frames. Include stationary holds, slow pans, rapid turns, the departure shot, off-trail walking and free flight. Check the editable scene and packaged demo across quality presets. Measure frame times separately with recording off. Keep each item open until its visible symptom has been checked in motion.

## Continue after the visual fixes

1. **Finish the survey stations.** The old placement left one foot 105 mm above ground and another 188 mm below. A temporary Canopy scene with telescoping legs measured all nine feet within 1 mm of the rendered ground on High. Carry the setup into the scene generator and linked relay prefab. Add Studio controls for travel, swivel, settling and individual contact readouts. Flag a leg that cannot reach. Check all three relays on Low, Balanced, High and Ultra with the `footing` command, then inspect the actual walk. Aim for a 3 mm maximum absolute clearance and no visibly buried or suspended pads.
2. **Finish the dirt and trail pass.** Keep gravel, shale chips, needles and compacted fines where the path clears larger plants. Preserve painted exclusions and individually removed objects. Tune variation by slope, runoff, canopy and traffic. Compare the same stations from eye level and close to the ground, in daylight, wet conditions and lamplight. Check moving footage for repetition, shimmer, popping, floating litter and sliding tracks. Verify an artist can change a rule, undo it, save and reload.
3. **Establish a performance baseline.** Replay Canopy, Sedge and Night shift at 1080p High without capture overhead. Record hardware, frame-time percentiles, frames above 16.67 ms and memory peaks. Investigate the dusk shadow spikes first. Keep captures and performance runs separate. A 60 fps average alone can hide interruptions.

## Scale the world and the tools

4. **Stream the world in regions.** Start with a traversal test larger than the resident memory budget. Add asynchronous loading, distant proxies, texture and mesh budgets, eviction and instrumentation. Keep collision, scatter, lighting and edits continuous across borders. Test quick reversals, teleports and returning to an edited region. [DICE terrain and virtual texturing](https://gdcvault.com/play/1015414/Terrain-in-Battlefield-3-A)
5. **Make content builds incremental.** Track source dependencies, settings and tool versions. Rebuild only affected cells, materials, probes and packages. Demonstrate unchanged, one-asset and clean builds producing equivalent playable output. Add shared build caching after local invalidation is reliable. [DICE pipeline caching](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/scaling-the-pipeline.pdf#page=25)
6. **Build a distinct second landscape.** Proposed test scene is an alpine valley with exposed rock, snow, running water and long sightlines. Add reusable spline and terrain layers for paths, banks, drainage and biome transitions. Edit a river or trail in Studio and verify terrain, materials, scatter and collision update together. Ship a playable objective that crosses region boundaries. [EA procedural terrain tools](https://gdcvault.com/play/1029086/)
7. **Improve outdoor light and weather.** Connect evolving sky, cloud shadows, precipitation, runoff, wetness, exposure, reflections and indirect light. Check the same route through a weather change and from shelter into daylight. Measure cost and temporal stability at each quality level. [Frostbite atmosphere](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/s2016-pbs-frostbite-sky-clouds-new.pdf) and [dynamic indirect light](https://advances.realtimerendering.com/s2024/content/EA-GIBS2/Apers_Advances-s2024_Shipping-Dynamic-GI.pdf)

## Stable release checklist

- [ ] Recheck all seven [Canopy visual defects](#resume-with-canopy-visual-fixes) in the packaged demo, including the unmarked areas beyond the objective route. Keep the motion comparisons alongside the gameplay results.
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
