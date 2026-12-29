# Dreamlight work queue

Development paused on 29 December 2026. [Alpha 1](https://github.com/Jdiller-86/dreamlight-engine/releases/tag/v0.1.0-alpha.1) includes Studio, the playable demo, saved lighting setups and Night shift. The source also includes experimental terrain and instrument support. The stock relay scene still needs the adjustable legs enabled.

## Resume here

1. **Finish the survey stations.** The old placement left one foot 105 mm above ground and another 188 mm below. A temporary Canopy scene with telescoping legs measured all nine feet within 1 mm of the rendered ground on High. Carry the setup into the scene generator and linked relay prefab. Add Studio controls for travel, swivel, settling and individual contact readouts. Flag a leg that cannot reach. Check all three relays on Low, Balanced, High and Ultra with the `footing` command, then inspect the actual walk. Aim for a 3 mm maximum absolute clearance and no visibly buried or suspended pads.
2. **Finish the dirt and trail pass.** Keep gravel, shale chips, needles and compacted fines where the path clears larger plants. Preserve painted exclusions and individually removed objects. Tune variation by slope, runoff, canopy and traffic. Compare the same stations from eye level and close to the ground, in daylight, wet conditions and lamplight. Check moving footage for repetition, shimmer, popping, floating litter and sliding tracks. Verify an artist can change a rule, undo it, save and reload.
3. **Establish a performance baseline.** Replay Canopy, Sedge and Night shift at 1080p High without capture overhead. Record hardware, frame-time percentiles, frames above 16.67 ms and memory peaks. Investigate the dusk shadow spikes first. Keep captures and performance runs separate. A 60 fps average alone can hide interruptions.

## Scale the world and the tools

4. **Stream the world in regions.** Start with a traversal test larger than the resident memory budget. Add asynchronous loading, distant proxies, texture and mesh budgets, eviction and instrumentation. Keep collision, scatter, lighting and edits continuous across borders. Test quick reversals, teleports and returning to an edited region. [DICE terrain and virtual texturing](https://gdcvault.com/play/1015414/Terrain-in-Battlefield-3-A)
5. **Make content builds incremental.** Track source dependencies, settings and tool versions. Rebuild only affected cells, materials, probes and packages. Demonstrate unchanged, one-asset and clean builds producing equivalent playable output. Add shared build caching after local invalidation is reliable. [DICE pipeline caching](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/scaling-the-pipeline.pdf#page=25)
6. **Build a distinct second landscape.** Proposed test scene is an alpine valley with exposed rock, snow, running water and long sightlines. Add reusable spline and terrain layers for paths, banks, drainage and biome transitions. Edit a river or trail in Studio and verify terrain, materials, scatter and collision update together. Ship a playable objective that crosses region boundaries. [EA procedural terrain tools](https://gdcvault.com/play/1029086/)
7. **Improve outdoor light and weather.** Connect evolving sky, cloud shadows, precipitation, runoff, wetness, exposure, reflections and indirect light. Check the same route through a weather change and from shelter into daylight. Measure cost and temporal stability at each quality level. [Frostbite atmosphere](https://media.contentapi.ea.com/content/dam/eacom/frostbite/files/s2016-pbs-frostbite-sky-clouds-new.pdf) and [dynamic indirect light](https://advances.realtimerendering.com/s2024/content/EA-GIBS2/Apers_Advances-s2024_Shipping-Dynamic-GI.pdf)

## Stable release checklist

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
