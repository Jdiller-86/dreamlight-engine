# A first project in Dreamlight Studio

Open `Dreamlight.exe` in the Windows distribution. A source build uses `target/release/dreamlight-studio.exe`. **F1** shows controls. **Ctrl+P** searches commands. Start with **File → Save as** and choose an empty, writable folder to make an independent copy of Canopy. Saving a sibling scene in the same folder shares the assets.

## Find your way

Hold the right mouse button and use **WASD** to fly. **Q** and **E** move down and up while you hold it. The wheel adjusts flying speed. Click an object, press **F** to frame it, then hold **Alt** and drag with the left button to orbit. Use the middle button to pan. Press **F11** to expand the viewport, then **Esc** to restore the panels.

Outside fly mode, **Q W E R** select, move, rotate and scale. Drag an axis or type a number into an inspector field. **Ctrl+D** duplicates the current object. **Ctrl+Z** and **Ctrl+Y** step through edits. **Ctrl+S** saves the scene or the active edited script.

## Change the trail

1. Press **B**. Select **Trail tread** in the lower drawer. Enable **Mask** in the inspector. Gold shows the highest coverage. Toggle **Bare ground** to read the edge without plants in front of it.
2. In **Rules**, increase the second distance value by about 0.25 m. This widens the area available to the small populations in the center column. Look at the instance counts and the coverage map. The seed keeps the distribution repeatable.
3. In **Surface**, check the material response and sculpt controls. Select **Paint** and drag on the scene to add density or hold **Ctrl** to subtract it locally. Use **Export 16-bit mask** to inspect the evaluated layer outside Studio. Turn off both previews when finished.
4. Select **Seepage** to inspect how water arriving from higher terrain creates a mask. **Root skirts** uses proximity to marked objects. Earlier masks can feed later ones. Use the stack in dependency order.
5. **Shift-click** a plant or stone to inspect the rendered pixel and its source. If the object is generated, the sampler offers extraction to an individually editable entity. Compare the terrain layer weights at the edge and center of the path.

**T** selects terrain tools. Under **Sculpt**, choose the brush and radius before dragging. The heightmap selector accepts imported project images. Use **Materials** to change the four layer sources and their physical scales. Set up the surface before authoring final footprints. A steep change to the path can also affect walking clearance and object positions.

For a cut bank with fine gravel, open **Material layers** and try these steps.

1. Under **Grain source**, choose a folder containing a diffuse texture, an OpenGL normal map and a packed occlusion, roughness and metalness map. Set a small tile size such as 0.55 m. Increase **Fine grain**. Lower coverage on layers that contain leaves or large stones.
2. Under **Exposed banks**, choose a layer to project across steep faces. Raise **Side blend** and adjust the slope threshold. **Preview side blend** highlights the affected area in orange.
3. Turn on **Preview layer mix**. Each material has a color key. Shift-click the ground to see the final percentages at that pixel. On a rock you can see how much of the pixel the soil coating covers. Switch back to Lit to inspect the original terrain weights below the same point.

Under **Tracks**, choose a sole or animal print. Click once, or drag with alternating feet enabled. Hold **Ctrl** to erase. In the viewport's **Lit** menu, **Pressure** shows the contact response and **GroundBlend** shows how nearby props meet the surface. Return to **Lit** to judge the result. After structural changes use **Lighting** to bake a new probe volume, then save the scene.

For a dry leaf, select **Hazel fall** and open **Ground cover** in its mesh inspector. Choose **Heart** for broad leaves with lobed bases, **Ovate** for rounded leaves, **Lance** for narrow ones, or **Mixed**. Adjust **Serration**, **Curl** and **Weathering**. **Generate** saves a new recipe and assigns it to that object. **Update all** replaces other uses of the same source too.

## Fit the soil to a tree or a stone

Preview **At the roots** in the sequencer. Press **B** and select **Root collar**. In **Rules** enable **Mask**, then look at the bases of the tall trees. Switch to **Bare ground** to see the complete shape under the trunks.

1. **Pivot** measures from the origin of each object and follows its scale. **Outline** projects every solid triangle, including overhangs. **Contact** projects only the part within **Reach** metres vertically above or below the incoming ground. Lift one end of a log to leave just the grounded end in the mask.
2. Set the outer distance for the collar and soften the boundary with **Feather**. These distances are in world metres for both mesh modes. In **Surface**, darken the collar, add wetness or raise a ridge of soil. The ridge affects subsequent layers. It cannot change its own input.
3. For a new layer use **Object footprint** and pick the source object or group. The mesh modes use active, static, solid surfaces. They skip scatter populations, cutouts, glass, skinned meshes, animations and fractured pieces. Place individual trees where you want a custom collar, or extract a generated tree first.
4. On a scatter population using this layer, set **Heading** to **Anchor** to grow along local +X away from the nearest source pivot. **MaskEdge** follows decreasing coverage over the sample distance. Turn it 90° to follow the border. **Spread** adds variation. These settings preserve each site's id, size and mesh variant.
5. To build a branching buttress, select `root_flare` as the population mesh and give it a bark material. Use **Drape** to follow local changes in soil height. Adjust **Y offset** to bury or expose the finer roots.

Run `.\dreamlight-cli.exe mask --layer 25 -o collar.png` from the Studio folder for a 16-bit mask and the coverage report. Omit the layer and image arguments to list every layer.

## Drop leaves and needles from the canopy

In **Biomes**, select **Under hazel** and open **Rules**. The source group includes planted trees and individual trees. The `tree_small_02_leaves` slot picks only the hazel foliage. Its projected area meets the earlier **Needle banks** mask to concentrate dry leaves at the edges of the trail. **Needle fall** uses the redwoods and **Windfall**.

1. For your own scene create a **Canopy** layer after any layers used to place the source trees. Choose a group or mesh under **From**. Use **Leaves** for cutouts and translucent foliage, or **Material** for a named slot.
2. Choose **Litter** to measure surface area or **Shade** to measure how much area faces the direction of travel. With vertical travel a horizontal leaf contributes fully to both, while an upright leaf casts almost no shade. **Above** sets the minimum distance above ground.
3. Set **Drift X, Z** in horizontal metres per metre of fall. A leaf 10 m high with X drift of 0.1 travels about a metre east on level ground. **Spread** sets how much the pattern broadens as the fall gets longer.
4. Click **Project**. Keep working while Studio measures the geometry. A changed source prevents a pending result from replacing your map. If you replace a model, material or texture file in place, project again manually. Save the scene to retain the new map.
5. Adjust **Density** and **Low, high** without projecting again. Combine the result with another mask, paint corrections, or invert it to select open ground. Set the layer on a scatter population and inspect its coverage preview. Project dependent layers in stack order.

The **Image** domain accepts a grayscale map from your project. White means full coverage. The top left corner corresponds to minimum X and Z. The image spans the full terrain.

From the Studio folder try these commands. The first two write raw 16-bit measurements. The last updates the saved layer and its project asset.

```powershell
.\dreamlight-cli.exe canopy --layer 21 -o hazel.png
.\dreamlight-cli.exe canopy --layer 26 --source 1 --mode Shade --drift 0.3 -0.2 --spread 0.03 -o shade.png
.\dreamlight-cli.exe canopy --layer 21 --apply
```

## Collect water in hollows

In **Biomes**, select **Rainwater** in Canopy and open **Surface**. Try **Rain (mm)** at 0, 9 and 30. **Preview water depth** shows the final pools. Hover over the small map to measure the deepest point under the cursor. Click a wet spot to frame that pool. **Export 16-bit depth** saves the final result with white at 100 mm. Shift-click a patch of soil in the viewport to read the depth. Open **Absorption by material** to change the fraction each surface absorbs. Check the volume held and drained. The **Saturated soil** layer uses that depth to darken the bed.

- **Add → Collect rainwater** adds a storm. Use an earlier mask as its input to water only part of the map. Neighboring hollows can still catch the runoff. The map edges drain freely. Sculpt a channel to an edge to drain a basin.
- **Add → Standing water** reads depth after the preceding operations. Use it for a material transition or to keep scattered plants off the submerged ground. Put this rule after any relief changes that affect the pool.
- In the tracks tool, pick **Standing water** under **Material response** to set the splash sounds. When the player steps in at least 1.5 mm of water, the game selects a take. An empty list falls back to the bed material. Play back a recorded walk to see the step ripple again.

To try a storm without changing the project, run these commands from the repository root. The first exports a linear 16-bit depth map, with 100 mm mapped to white. The second renders the saved scene. Add `--apply` to the first command to save the trial rainfall.

```powershell
.\target\release\dreamlight.exe rainfall --layer 22 --mm 30 --white 100 -o depth.png
.\target\release\dreamlight.exe render --view WaterDepth -o pools.png
```

To keep a few drops falling after a shower, place an object above a pool and add an **Emitter**. Pick the **Drops** preset. Adjust the source radius and release rate, then scrub **After rain** to follow a drop from release to impact. A fixed source repeats each fall and splash at the same times. Drops stop at the terrain or water surface. They pass through other objects, so check the space beneath a branch.

Enable **Sound on water contact** to give that emitter its own set of recordings. Click **+** and choose a file for each variation. Each wet hit picks a take, scales the pitch by drop radius and uses the impact speed to set loudness. Dry land stays quiet. Use **Impact gain** for the source and the **Ambience** mixer channel for the group.

## Move soil with rainfall

Press **B** and select **Trail wash** in Canopy. In **Surface**, toggle **Preview sediment**. Amber shows material that left a cell, blue shows deposits. Turn on **Bare ground** to remove scattered objects while inspecting the shape. Shift-click a patch in the viewport to read the change in millimetres.

To start from scratch, choose **Add → Paint rainfall** and paint over a slope. In **Surface**, choose the amount of rain per cycle, soil load, infiltration, and maximum depths of cutting and filling. Increase a material's resistance to protect hard surfaces. Any existing region, such as a path, can also use **Erode** as its sculpt operation.

Add **Exposed ground** or **Sediment deposits** below the erosion layer. Set the two depth values in **Rules**. The mask rises from zero to full strength between these values. Any subsequent layer can use the mask for painting, ground cover or object placement. Canopy uses **Uncovered gravel** and **Silt fans** this way.

## Make a surface graph

Open **View → Surface graph** or double-click **Alluvium** under **Assets → Materials**. This graph drives the exposed banks, the fourth terrain material and two layers of projected grit in Canopy. The trail scan supplies color, height and packed surface properties. Procedural channels cut through the scan. The same runoff mask softens the cracks and changes the roughness of the soil.

![The Alluvium graph, its input maps and the resulting material in Studio](surface.png)

1. Open the **Alluvium** menu in the top bar. Use **Save as…** to make a working copy under `assets/surfaces/`. **New surface** offers Silt, Lichen, Weathered steel and an empty graph.
2. Click **Surface** at the right edge of the canvas. Change **Wetness** and **Soil breakup** to explore the result. Select **Lit** on the right to check a flat tile, then **2×** to check its seams. Drag across the preview to rotate the light. Double-click to reset it. The preview resolution and bake resolution are independent.
3. Click **Plate edges** and press **Space** to inspect the mask. Adjust **Black**, **White** and **Exponent**. Press **Space** again to see the complete material. **Esc** cancels a wire, exits isolation or returns to the scene. You can preview a disconnected node while working on it.
4. Choose **Add node** or right-click clear canvas space. Drag between the output on the right of one node and an input on the left of another. You can also click the two sockets in sequence or use the **Inputs** list. Right-click an input to disconnect it. Amber carries color, green carries a value and blue carries coordinates. Scalar inputs take the luminance of a color.
5. Drag a node to move it. Drag empty space to pan and scroll to zoom. **F** fits the graph. **Ctrl+F** finds a node by name, operation or ID and zooms in on it. The flow arrow arranges the graph. Use **Ctrl+D** to duplicate a node and **Delete** to remove it. **Ctrl+Z** and **Ctrl+Y** undo and redo graph edits.
6. **Bake & save** or **Ctrl+S** writes the maps and recipe. **Apply** assigns the result to the chosen terrain layer, the detail texture, a decal or a selected mesh slot. **Ctrl+Enter** applies it to the selected mesh or decal. The scene assignment is a separate undo step. Save the scene once back in the viewport.

**Width** measures a single tile in metres. **Relief** specifies the black to white range in millimetres used to derive normals and cavity shading. Match the target's tile size to the width to preserve the slope. A terrain layer's displacement and a decal's relief strength remain independent controls.

Use **Subgraph** to pick one of six outputs from another saved graph. UV, A and B override its coordinates and parameters. Unconnected pins preserve its defaults. Multiple outputs with identical inputs share the work. Re-bake dependents after editing their sources. Check or package a game to detect out-of-date inputs.

Run these commands from the project root with the CLI on your path. In a Windows Studio download, use `dreamlight-cli.exe` in place of `dreamlight` and work from the folder that contains `Canopy.dream`.

```sh
dreamlight surface assets/surfaces/Alluvium.dlgraph --check --shader Alluvium.wgsl
dreamlight surface assets/surfaces/Alluvium.dlgraph --solo 6 --view color --preview Fissures.png
dreamlight surface assets/surfaces/Crust.dlgraph --preset silt --size 2048 --preview Crust.png
dreamlight snapshot Canopy.dream --surface assets/surfaces/Crust.dlgraph -o Studio.png
```

`--check` validates without a GPU. `--solo` leaves the saved material intact. A regular bake rewrites the specified graph after a successful compile. Omit `--preset` when editing an existing graph. Use `--root projects/Stillwater` on the `surface` commands from a source checkout.

## Project a material onto a surface

1. **Shift-click** a patch of bare ground or an opaque object and choose **Place decal** in the sample panel. The box points into the surface. The projection follows an object when it moves. A mark on a generated instance follows its layer as a whole.
2. In **Decal**, choose **Paint** for a new color, **Stain** to darken the existing color or **Relief** for a coating that keeps the original color. Select a baked surface graph, an image with optional alpha or a material folder with `diff` and optional `alpha`, `normal`, `arm`, `ao` and `height` maps. The packed channels are occlusion, roughness and metallic. Use **Roughness** and **Metallic** for fixed values.
3. X and Z control the image size. Y controls the projection depth. A shallow box keeps a road marking off surfaces underneath. Tighten **Angle limit** to reject sideways surfaces. **Wear** chips the edges and interior. Positive **Settle** fills cavities first. Negative values concentrate the material on exposed edges. Higher **Draw order** values land on top.
4. With the decal selected, **Shift-click** another spot and choose **Stamp another**. This copies the material and dimensions with another wear pattern. The sampler and regular selection still hit the supporting surface. Select an existing mark by name in the hierarchy.
5. To distribute a decal, choose **Add component → Scatter on terrain** for a ground mark or **Scatter on parent mesh** for a mark on a static model. Change density, size, spacing, slope, seed and culling distance. **Mask** follows a biome layer. **Contour** runs the X axis along contours. **Downhill** turns it with the slope. The scatter transform moves the population. **Stamp size** sets the dimensions of each projection before random scaling.
6. Use **Show decal coverage** to check the result. Amber shows paint, blue shows stains, violet shows relief. Shift-click a visible mark and click its name to edit the whole layer. **Detach mark** keeps a generated mark as an editable object. **Remove mark** omits just that site. Undo restores it. Studio draws bounds for up to 32 nearby stamps on a selected layer. **F2** shows the visible count, passes and copied area. Wide marks that overlap each other cost more.

To inspect Canopy, select **Seep lines** in the hierarchy. The **Damp tread** mask puts stains in damp patches of the trail. The neighboring **Shale pockets** and **Silt threads** layers follow erosion and deposition. From a source build, try `dreamlight snapshot --decals --sequence 2 --time 7.75 --panel profiler`.

Projected relief changes shading. Use a terrain sculpt operation or mesh when you need a physical ridge. Translucent glass, water and sky are outside the opaque receiver pass.

## Grow detail on a mesh

Select a boulder, tree, fallen log or a whole terrain scatter. In the Inspector, open **Add surface layer** and pick **Moss cushions**, **Shelf fungus** or **Leaf drift**. Studio creates an editable child. You can change its mesh to a different model or generate a new family in **Ground cover**.

1. Under **Surface scatter**, choose the receiving material. Try **Bark** on a redwood. A tilt of 0° selects upward faces, 90° selects walls and 180° selects undersides. **Above land** measures height relative to the terrain directly underneath.
2. Use **Plants / m²** for a density that holds across differently sized rocks. The displayed area covers all eligible triangles before the filters. The accepted count includes the effects of spacing, slope and masks. Fixed count instead makes up to ten attempts per requested instance.
3. Adjust **Patch** and **Clumping** together. For moss on the shaded side of a log, increase **Facing bias** and turn the direction toward the shade. Use **Downhill** heading on shelf fungus to keep the caps level. **Normal lift** moves the pivot away from the support. A small negative value buries the base.
4. Check **Limit to sphere around pivot** to dress only part of a mesh. Move the child with **W** to reposition this volume. Drag the layer onto another static object in the hierarchy to change supports.
5. Enable **Tint surface at contact** for moss, a damp patch under a clump of grass or dirt under loose gravel. Its radius scales with each instance. Use **Shift-click** on a detail to remove it or make it unique. Removing the generated instance removes its mark.

Save the supporting object as a prefab to include all its layers. Supports can be rigid meshes or terrain populations. Placement uses opaque triangles from the source mesh in its resting pose. On generated trees, the sampler follows the relief built into the bark and the slope under a **Rooted** base. It ignores leaf cards, skinned parts, shader motion, fine shader displacement and transparency. Use static collision shapes for generated obstacles. Shading and motion on animated surfaces are outside this tool's scope.

## Light the ground under foliage

Choose **High** or **Ultra** and go to **Environment → Rendering → Screen-space bounce**. Use **Preview bounce** to isolate light returned from visible sunlit or emissive surfaces. In Canopy, look under a fern near the edge of a sun patch. The leaves return green light and soil returns brown. Press **Preview bounce** again to see the combined result.

- **Radius** controls how far the shader searches in metres. Begin around one metre for a wooded trail.
- **Thickness** estimates the depth behind the visible face of a solid object. Increase it if a thin wall leaks light. Translucent leaves use a smaller limit.
- **Bounce gain** changes the returned color. Zero keeps nearby occlusion. **Occlusion** changes the shadowing separately.

The effect uses surfaces visible to the camera. Keep a diffuse probe bake for offscreen surfaces. Low and Balanced use a simpler occlusion pass. Turning the effect off preserves the sliders.

## Aim and shape a lamp

![Sedge’s driving lamp, measured across two vertical planes and projected onto a target two metres from the fixture](lamps.png)

Select a point or spot light and open **Lamps** in the lower workspace. Click **Aim**, then click the part of the model or ground that should receive the center of the beam. A lamp under another object keeps its mount and inherits the parent's motion. **Guides** shows the range or cone. **Solo** temporarily isolates that lamp from the other local lights. Sun, environment and baked lighting remain available.

1. Use **Peak cd** for luminous intensity. Set the range in metres and adjust the full cone angle of a spot. Use the **Beam** file picker for a photometric profile. Dropping an IES file on a selected lamp keeps its peak setting. With no lamp selected, Studio creates a point light at the file's peak. **Use peak** restores the file value.
2. The polar plot shows the C0 and C90 sections after cone clipping. Hover over it to read candela. Drag the distance and width above **Target** to meter an unobstructed plane perpendicular to the source. Hover to move the probe. The target includes color, range and angle. It excludes flicker, occluders and fog.
3. Use **Lux** in the viewport for the direct light reaching the actual surfaces. The scale under the target runs from 0.001 to 1,000 lux. The values describe the virtual light model. The sun, bounce and sky are excluded. **Shadows** shows blocked rays in red and clear rays in pale blue. Gray indicates little or no direct light.
4. **Cast shadows** reserves one view for a spot and six for a point. The list shows the views allocated in the last frame. A dash means that lamp was outside the render. **Limit** means the lamp still emits light but could not fit in the twelve available views. A light can regain its shadows as the camera moves.
5. Choose **Design** for an editable two-lobe pattern. Set width and height in degrees at half intensity, tilt the beam, set its edge and adjust the lobe separation with **Split**. The plots update before saving. **Save and apply IES** adds an asset to `assets/library` and assigns it in one undoable edit. Undo keeps the new asset in the library. Opening Design on a beam saved this way restores the parameters. Imported measurements remain unchanged.

Try `sedge_fan.ies`, `station_hood.ies` and `lock_gate.ies` from the sample's lighting folder. All three are [synthetic examples](../tools/lights.py). To inspect a different file without starting Studio, use `dreamlight photometry lamp.ies --polar 15 --azimuth 90`. The reported flux integrates the profile before tint, cone clipping or attenuation.

### Find overlapping lamps

Choose **Density** in **Lamps** to see the number of light tests the renderer performs at each visible surface. Dark slate means zero. Blue is one, green is eight, gold is 32 and red is 128 or more. A hot tile can still be dark in **Lit**, since the shader checks beam shape and shadowing after this first filter.

Shift-click a surface, then expand **Lights** in the sample. The header shows how many lights were tested there out of all lights in the camera view. Click any lamp within range to inspect it in **Lamps**. The distances are measured to each source. Try reducing the range of distant fixtures before changing peak brightness. **Solo** is useful for tracing a particular reflection or pool of light.

To try a larger example from a source checkout, use the [Viaduct generator](../examples/viaduct.rs). It builds a hall from Studio primitives and includes a moving camera. Choose a new output file and any count from one to 1,024. The last two commands compare the same warm camera run on the same device.

```powershell
cargo run --release --example viaduct -- Viaduct.dream 512
.\target\release\dreamlight.exe render Viaduct.dream --view LightDensity --inspect 0.24 0.79 -o Density.png
.\target\release\dreamlight.exe bench Viaduct.dream --sequence 0 --frames 120 -o Clusters.json
.\target\release\dreamlight.exe bench Viaduct.dream --sequence 0 --frames 120 --all-lights -o Direct.json
```

## Relight a scene

![Sedge approaching on a lit forest trail at dusk](night.png)

Open `Sedge.dream`. In **Environment → Lighting setups**, choose **BlueHour** and click **Apply to scene**. Four lamps switch on. The sky, fog, film, exposure and indirect light change together. **Ctrl+Z** restores the daylight version. A double-click on a lighting file in Assets also applies it. Its two reference balls show the saved sky on diffuse and polished surfaces. Inspect local fixtures and baked reflections in the viewport.

To make your own version, adjust the environment, enter a name and click **Save lighting setup**. The project gains a portable `.dlenv` file. Saving another version leaves existing menu references intact.

- Choose **Film and exposure** to include post effects, lens and color grade.
- Choose **Local light settings** to include lamp properties and active switches. Each saved lamp matches its original object by ID and name. Its transform and parent stay editable. A missing lamp cancels the whole application. Leave this off to share sky and weather between unrelated levels.
- Choose **Baked light and reflections** after baking for this scene. A setup saved without this option clears the old bake when applied and keeps the probe layout for a fresh capture.

In **Player & camera → Start screen**, point two entries at the same scene. Leave one on **As authored** and assign your setup to the other's **Lighting** field. Both choices use the original layout, physics and gameplay rules. Start the exported game to test both choices.

On the command line, use a project-relative key. The following commands relight a saved map, run the same controls at dusk, and bake a new version that keeps the original files intact.

```powershell
$map = "projects/Stillwater/Sedge.dream"
$sky = "assets/lighting/BlueHour.dlenv"
.\dreamlight-cli.exe render $map --lighting $sky --time 5.2 -o dusk.png
.\dreamlight-cli.exe replay projects/Stillwater/Sedge.dlplay $map --lighting $sky -o night.json
.\dreamlight-cli.exe bake $map --lighting $sky --save-setup "New dusk"
```

## Shape light in the air

In **Environment → Volumetric light**, enable **Light fog in 3D**. Set **Range** to cover the region you can see. In **Atmosphere**, adjust the overall density, clear distance and falloff. Try a low sun angle and increase **Light shafts** to make openings between the trees visible. In Canopy the large valley bank sits behind the tram, keeping the cabin clear. **Isolate scattering** shows the contribution from the air at each visible surface.

Use **Create → Mist volume** or search for it with **Ctrl+P**. Placing a volume turns on 3D lighting even if the environment switch is off. You can also add the component to an existing entity.

1. Choose an ellipsoid or box. Scale sets its full size in metres. Move or rotate the wireframe to cover a gap, a hollow or the space around a light.
2. Set the tint, density and feather. Variation gives the volume uneven density. Scale controls the size of the patches and drift sets their speed in world coordinates.
3. To open a clear path, add a second volume and enable **Clear existing fog**. A removal value of one clears the center. Clearings affect all overlapping fog regardless of their order in the hierarchy.

Press **F2** to check the volume pass and grid memory. Low and Balanced reduce grid resolution. A high history weight smooths moving shafts but may leave a trail after fast lighting changes. Enable **Cast shadows** on a nearby lamp to block its beam in the fog behind a wall.

## Capture reflections

Open **Lighting → Local reflections**. Fly the camera to an open space near a reflective object and choose **Add at camera**. Enable **Show influence boxes** to see which surfaces use that capture. Adjust the half size to match the distance to nearby walls, trees or rock faces. Overlap neighboring boxes along a moving object’s path. **Fade** is the width of the transition inside each box, in metres.

Choose **Bake light** or **Rebake**. The editor keeps working while it captures the static surroundings in six directions and filters them for different roughness values. Moving rigid bodies stay out of the bake. **Mirror view** shows the reflections on all surfaces. Use it to check the reflected horizon and transitions between captures. Switch back to **Lit** to judge actual surface materials. Set **Gain** to zero to disable one box.

A scene can have up to eight captures. Begin at 128 or 256 pixels per face. A 256-pixel capture costs about 4 MiB with all mip levels. Size, fade and gain changes take effect immediately. Moving a capture temporarily disables it until rebaking. Rebuild after changing geometry, source textures or lighting. The game pack includes the local reflection atlas linked from the light field.

## Recover detail in shade

Open **Environment → Film & exposure**. Start with **Exposure** to set the overall brightness, then turn on **Local exposure**. In Canopy try **Forest floor** at 7.75 seconds. The same view contains sunlit leaves and a shaded bank.

- **Shadows** and **Highlights** set the maximum change in stops for the surrounding light. A stop is a factor of two before the tone curve.
- **Edge weight** helps a dark branch keep its own exposure against a bright sky. Reduce it if gentle gradients begin to look uneven.
- **Fine contrast** controls small variations around the local brightness, such as grit and veins. Excessive values also bring out noise.

Choose **Show exposure map**. Amber indicates a lift, blue indicates a reduction and gray indicates little or no adjustment. Measurements use the current frame, so a cut to a different shot needs no warm-up. Exposure works independently of the display color table. Turn local exposure off for a fixed, scene-wide response.

```powershell
.\dreamlight-cli.exe render --sequence 2 --time 7.75 --view Exposure -o Exposure.png
.\dreamlight-cli.exe study --sequence 2 --time 7.75 --x shadow-lift --y highlight-recovery --dx 0.5 --dy 0.25 -o Range.png
```

## Match color across scenes

Choose **View → Color curves**. The graph starts with a snapshot of the viewport. Click to insert a point, drag to reshape the curve or edit **In** and **Out** numerically. The two endpoints control black and white. The curved arrow resets just the selected channel. Use **RGB** for a common transform or work on Red, Green and Blue individually. **Sample levels** updates the background histogram after a change in lighting or framing.

**Compare** leaves the left half of the viewport ungraded. The split only appears in Studio. **Amount** mixes the original image with the result. Import a display-referred `.cube` table for a finishing look. The **LUT** menu lists project tables. Double-click a table under **Assets → Materials** to use it. **Export .cube** saves the curves, the imported table and the amount as a single 33 × 33 × 33 table. When you apply this export to a fresh scene, leave its curves at identity and its amount at one. Set exposure and tone mapping separately.

```powershell
.\dreamlight-cli.exe look -o Canopy.cube
.\dreamlight-cli.exe render --sequence 2 --time 7.7 --grade-split -o Split.png
```

## Compare two settings

Choose **Environment → Sun & sky → Compare settings**, or open the same control under **Terrain → Materials**. The columns vary one setting and the rows vary the other. A step is the difference between neighbors. **Render 9 views** freezes the current camera and time, including a sequence preview. It runs a separate renderer in the background. Choose a tile and press **Apply pair**. Ctrl+Z undoes both values in one edit. When you change the controls, press **Render again** to take another snapshot.

To save a larger comparison, use the command line from the Studio folder.

```powershell
.\dreamlight-cli.exe study --columns 5 --rows 5 --dx 4 --dy 3 -o sun.png
.\dreamlight-cli.exe study --sequence 2 --time 7.75 --x grain-size --y bank-slope --dx 0.12 --dy 6 -o ground.png
.\dreamlight-cli.exe study --sequence 2 --time 2.1 --x bounce-radius --y bounce --dx 0.35 --dy 0.6 -o light.png
```

Each PNG has a matching JSON file with the camera, time and values for every tile. Higher values for the vertical control appear at the top. The current baked light stays fixed during comparison. After choosing a new sun position or changing a surface, open **Lighting** and rebake.

## Reuse a group without losing local edits

In Canopy, expand **Crown survey** and select **Connect ridge relay**. The blue package icon marks a linked root. The three relays share a model, a switch and two child lights. Each one keeps a separate name and placement. Click the instance count to switch between them. Click **Survey relay** to find the file in **Assets**.

1. In your own scene, select a group and use **Save prefab**. Choose a new `.prefab` name inside the project to link the original. Saving a copy of an already linked object writes an independent template. The file contains the hierarchy and internal object references. References outside the group stay local.
2. In **Assets**, choose **Prefabs** and double-click the template, or drag it into the viewport. Duplicating a linked root also keeps the link. A child may be listed before its parent in the file. Stable object ids connect the parts.
3. Move, rotate or scale the root. These changes and its parent belong to this placement. Edit a child light's intensity. The override appears in the inspector of every member of this instance. Hover over it to compare both values. Click the curved arrow to reset just this field.
4. **Apply…** previews a change to the shared file, including new or deleted children. Review the counts and any conflicting fields. **Apply to source** writes the template and updates every instance of that source in this scene. Save the scene separately. Undo restores the scene state. The source file stays on disk.
5. Use **Update** after another scene or an external editor changes the file. Studio compares the saved baseline, the local object and the file. Independent edits combine. When the same field changed twice, the local value wins. Vector channels merge separately. Ordered collections such as event rules move together.
6. **More → Revert all overrides** restores the baseline, including missing linked children. Local additions stay. **Unlink instance** keeps the objects as they are and removes the link. If a source update removes a child you edited or referenced elsewhere, the child stays in the scene as an independent object.

The CLI can inspect a relay or write a separate scene after applying an update. Choose an unused output name beside the input scene.

```powershell
.\dreamlight-cli.exe prefab --object 501
.\dreamlight-cli.exe prefab --object 501 --update -o projects/Stillwater/Updated.dream
```

The player runs the expanded objects saved in the scene. File changes never silently rewrite a running game. Packaging includes linked sources and the assets referenced by the saved baseline and current file.

## Give an object a job

Open the **Crown survey** hierarchy or search for **Connect lower relay**. Inspect the relay's body and open **Logic**. Follow its interaction rules, target objects and goal action. **F5** enters the simulation. **P** pauses, **F10** advances one tick and **Esc** returns to editing. A launch begins from the player spawn. Move the player start under **Player & camera** to try another location.

### Wire events and review a run

**Logic → Graph** groups identical triggers on the left. Each wire leads to one action. The lower relay's **Interact** event scores a point, hides the blue light and enables the green one. The numbered cards show the order in which rules are checked. Delay can change when a scheduled action runs.

- Drag the blue port to an empty part of the canvas to add another action. Drag between a trigger and an existing action to reconnect it. The action keeps its target, arguments, condition and delay. **New rule** also works on objects with no connections.
- Click an action to change its trigger or target. Double-click for the complete **Rule** form, including variable thresholds and vector arguments. Use the up and down buttons to change execution order. Both views edit the same scene data.
- Drag a card to move it, drag the background to pan and scroll to zoom. The fit button brings all the nodes back on screen. **Arrange** clears manual positions. The layout saves with the scene. Ctrl+Z undoes a drag.
- Play, interact and return with Esc. **Trace** keeps the last 512 decisions and final variable values. Search for a signal or object. **Skipped only** finds failed conditions, once-only skips and circuit limits. A gate shows the value at scheduling time. **Fired** means the engine dispatched the action. Its target can still be inactive.
- To review a recorded session, choose **Open report** and load the JSON output of the replay command below. Select a row to jump to the connection. Edited or removed connections remain readable with navigation disabled. The report is read-only and loading it leaves the scene untouched.

For an offscreen view of a report, run `dreamlight-cli snapshot --logic-report walk.json -o trace.png`. The graph design draws on the public [Frostbite Schematics presentation](https://media.gdcvault.com/gdc2019/presentations/Gillberg_Jonas_AIForTesting.pdf#page=16). Dreamlight's event graph operates on one source object at a time.

### Material slots

Select an imported model and open **Material → Slot**. The whole mesh provides defaults. Pick a named glTF material and enable **Override this slot** to give just those faces a texture set, tint, surface properties or a linked `.material` file. A dot marks edited slots. Clear the checkbox to inherit changes from the whole mesh again. Ctrl+Z undoes either action. The asset browser assigns materials to the selected slot. Saving a material exports that slot’s settings.

Shift-click a surface and follow **Edit material** in the sample window to find its slot, including on a generated plant. On the west anchorage, try the **Timber** slot. The board scan runs along each plank and leaves metal bolts and painted braces independent. Use unique names when exporting a model. Fallback names for duplicate or unnamed materials depend on export order.

Set **Coverage** to **Glass** for panes, then adjust opacity, roughness and weathering. For an ordinary translucent surface use **Blend**. **Cutout** keeps crisp edges on leaf cards. **Auto** follows imported alpha settings and treats a separate `alpha.png` silhouette as a cutout. Blended surfaces sort by instance, so split intersecting panes into separate pieces. Glass retains its own depth and motion for camera focus and selection.

### Wear through paint

Open Sedge and select **Pilot Sedge**. In **Motion**, scrub to 5.38 seconds for a clear view of the front panels. In **Material** choose the whole mesh or override an individual slot. Enable **Layered paint wear**.

- **Under paint** sets the surface exposed by chips and scratches. Choose Steel or Alloy for a reflective base. Choose Primer or Rubber for a matte surface.
- **Edge loss** favors convex bevels. **Scratches** adds short, tapered cuts. **Grime** lets soil gather in cavities. **Dust** settles on exposed upward surfaces. Ordinary **Weathering** remains available for broad stains.
- **Inspect wear** shows exposed material in amber, built-up grime in cyan and the dust film in violet. Switch back to **Lit** to check the roughness, highlights and shallow relief.

The finish applies to opaque, lit materials without transmission or emission. A hard split in the mesh normals has no measurable curvature within either triangle. For edge wear, bevel the corners and smooth the normals across the bevel. Scratches and grime also work on a flat panel. Keep the source mesh in metres to preserve the size of individual marks.

```powershell
.\dreamlight-cli.exe render projects/Stillwater/Sedge.dream --time 5.38 --view Coating -o wear.png
```

### Let light through a leaf

Select **Periwinkle** in Canopy and open **Material**. **Check transmission** highlights the light coming through thin surfaces. Shift-click in the viewport to read the fraction and the linear filter color. Move around a sunlit plant in **Lit** view to see the difference between its two faces.

Enable **Thin material override** to copy the imported setting. **Through light** moves diffuse energy from the front to the back. **Light filter** tints it. Set the amount to zero to suppress transmission, or clear the override to return to the source. A thin sheet can be completely opaque to the camera while transmitting sunlight. Use **Cutout** or **Opaque** for that effect. The simpler **Leaf scattering** slider uses the base color to approximate a backlit plant.

Import a glTF with [diffuse transmission](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_materials_diffuse_transmission), or put an sRGB `translucency.jpg` beside a masked plant model. PNG and WebP color maps also work. A custom material folder can include `translucency` for the filter and `transmission` for the linear amount in **alpha**. Keep `diff` for reflected color and `alpha` for the silhouette. All maps on a slot must share the same UV layout and transform. If the source has no diffuse transmission setting, enable the override to use the custom pair.

### Cut a rigid object into physical pieces

In Canopy choose **Fracture** and select **Instrument case #540**. The workbench holds a copy above a test surface. Drag to orbit, scroll to zoom, and compare **Intact** with **Separate**. **Separation** moves the pieces for inspection without changing the mesh or launching physics. Click **Impact** to hit the object from your viewing direction, pause and step through the result. Use **Play speed** for slow motion. Switch to another drawer to return to the world.

For your own asset, select a rigid object and use **Add breakable**. A rigid body in the Inspector gives the player something to hit. **Health** sets the damage threshold. **Impulse**, **Lifetime** and **Blast** govern ejection, cleanup and nearby impacts. Adjust **Crater** in the Inspector to dig into soft terrain. In Canopy, two left clicks on an instrument case will break it.

- **Cells** cuts the source triangles. **Pieces** sets the requested count up to 96. **Seed** gives a repeatable layout. Increase one **Stretch** axis to make longer splinters in that local direction. Empty cells are omitted.
- **Cut finish** sets stone, wood, alloy or foam. Adjust reflectance and color after choosing a preset. Changes participate in scene undo. Save the scene to keep the recipe. The preview camera, moving pieces and floor stay in the workbench.
- Choose closed, rigid geometry for solid cuts. The tool leaves flat labels and sheets thin. Open or intersecting contours can leave gaps. An alert reports sections it could not close. The simulator uses a convex hull per piece and a thin box if a hull cannot be built. Use **Chips** for inexpensive box debris or for skinned assets.

The CLI creates a matching PNG and JSON geometry report. Use `--intact` for the original or `--gap 0` for a fit check. The impact view advances at 60 physics steps per second.

```powershell
.\dreamlight-cli.exe fracture --entity 540 --gap 0.52 --distance 3.2 -o pieces.png
.\dreamlight-cli.exe fracture --entity 540 --impact 0.14 --distance 4.6 -o impact.png
```

### Add a script

For your own project, **Ctrl+N** creates a scene with a cube. Import assets with **Ctrl+I**. Use glTF or GLB for models and keep external buffers and textures beside the source file. A script runs once per fixed tick on each object that owns it. In the **Script** drawer, try a rotating object with a message on interaction.

```rhai
ry += dt * 30.0;
if interact {
    message = "Beacon active";
    signal = "beacon";
}
```

Read `time`, `dt`, `score`, `player_x`, `player_y`, `player_z`, `hit` or `interact`. Write local position `x y z`, rotation `rx ry rz` in degrees, `visible`, `impulse_x`, `impulse_y`, `impulse_z`, `message` or `signal`. Keep per-object data in `state`. A rule can react to a named signal. The [script host](../src/script.rs) applies an operation budget and reports script failures. Use trusted projects and assets.

## Animate a walking rig

Open `projects/Stillwater/Sedge.dream`, expand **Field service**, select **Pilot Sedge** and open the **Motion** drawer. Drag across the timeline to preview a landing. Click a row label or an ankle to edit that foot. The green spans show support. Amber arcs show swing. **Follow** moves the view with the character. **F** frames the current pose. Turn off **Joints** for a clean view.

![An articulated machine on the trail with its six contact tracks below the viewport](motion.png)

1. **Gait** controls the rate of travel, distance between steps of the same foot, lift and fraction of each cycle on the ground. An open path eases in and out. Adjust the balance radius for the size of the body and the slope tilt to set how closely it follows the hill.
2. **Feet** binds a glTF tip to its two parents. Select the tip of a chain such as hip, knee and ankle. **Fit to rest pose** reads the foot position and bend plane from the model. Set the pad radius to the physical support width divided by two. Stagger the phases so the body has support throughout a stride.
3. **Route** uses the object as the first waypoint. Click **Place on terrain** to add points. Drag a numbered point to move it or edit X and Z in local metres. Undo and redo work for both. Two or more distinct waypoints beyond the start allow a closed route.
4. **Contact** sets the print shape, pressure and sound. Pressure zero leaves the ground unchanged. The ground material supplies the step sound if footsteps are enabled. Each landing can also choose a clip from the rig, such as a mechanical latch.
5. **Drive** sets acceleration, turning rate, climb limit, the steering cylinder and the chase camera. Arm length is the distance from the view pivot to the lens. Wall clearance sets the radius of the sphere swept along the arm. Ground clearance lifts the view over banks and undergrowth.
6. **Logic** can start, pause and restart a walk with **FollowPath**, **PausePath** and **RestartPath**. **Footfall** accepts a tip joint name or an empty name for all feet. Use **Arrive** to start the next action at the end of an open path.

To author another walker, import a complete uniformly scaled glTF hierarchy, select it and use **Add component → Walking rig**. Give each tip a unique name. A collision body is optional and must be kinematic. Keep scatter and navigation agents on separate objects. A regular **Animation** can drive other parts of the model at the same time. The sample plays a four-second scan on a separate joint above the chassis.

A red link means the two bones cannot reach the requested point. Shorten the stride, change the pole, lower the body or move the waypoint.

### Check a landing

![Checking a loaded foot in the Contact inspector on the ridge](footing.png)

With the walk paused, choose **Motion → Contact** and select a rigid foot. Hover over the map to read the clearance between that part of the mesh and the displaced soil. Blue marks a gap. Mint means the underside lies within 3 mm of the ground. Coral marks penetration deeper than 3 mm. The closest point can be at the edge when the foot bridges a hollow.

For the **Pad** tread, raise **Settlement (mm)** to let the rig press into the rounded terrain and leave a sloping bed. Set it to zero to use the collision triangles. Enable ground geometry and footsteps for visible impressions. The pressure and settlement controls change how far the foot sinks. Check several landings before applying the same settings to a different leg size.

Use `gait` to check joint reach and drift. Use `footing` to check the mesh against terrain from a following camera. A foot must have rigid geometry attached to its end joint. The report includes the starting stance and each new landing. The two tolerances use millimetres. The JSON reports distances in metres. The map excludes separate scene meshes.

```powershell
dreamlight-cli gait projects/Stillwater/Sedge.dream --object 900 --fps 120 --tolerance-mm 1
dreamlight-cli footing projects/Stillwater/Sedge.dream --object 900 --quality High --tolerance-mm 3
dreamlight-cli snapshot projects/Stillwater/Sedge.dream --panel Footing --select 900 --time 5.34 --foot 1 -o footing.png
dreamlight-cli replay projects/Stillwater/Sedge.dlplay projects/Stillwater/Sedge.dream -o encounter.json
```

### Give the player control

1. Use **Logic** on a walker. Set the event to **Start** to drive immediately, or **Interact** to let the player approach on foot. Choose **Pilot** with target **Self**. A rule on another object can target the walker instead. Sedge uses **Arrive** to make the action available after the descent.
2. **WASD** moves relative to the camera. Use the mouse to orbit, **Shift** to accelerate and **R** to reset the machine to the pose at connection. A standing turn cycles the legs even when forward travel is zero. Releasing the movement keys lets each foot settle.
3. Use **Objective** to replace the prompt. **Guide** points at the target object with a vertical lift in metres. The distance, **Enter** and **Leave** events, navigation targets and script player position follow the machine. The screen marker moves to the edge if you turn away. Use **ClearGuide** at the final destination.
4. **Disconnect** returns to the operator. The machine parks where you left it. **RestartPath** hands it back to the authored route.
5. Add a static **Rigid body** to a scatter layer to block the player or the camera. For rocks, try **Hull**. Use **Triangles** when a hollow must stay open. The collision cooker selects the same source variant as the renderer, bakes its topology once and shares identical sizes. Dynamic foliage bending and vertex-level drape do not change static colliders.

The Sedge recording includes the climb and all three loop crossings. While connected, each checkpoint saves the machine position, facing, planted feet and current guide. To regenerate it after editing the level, run `cargo run --release --example field_test` from the source checkout. This overwrites `projects/Stillwater/Sedge.dlplay`.

## Make plants react to a passing player

1. In Canopy, select **Sword ferns** and look at the material's **Flexibility**. Start around 0.8 for a fern or 0.35 for a low shrub. Zero keeps the object rigid. Use a mesh with its origin at the base of the stem.
2. Choose **Test plant motion**. With the select tool active, move the pointer over the terrain to put a virtual player at the orange ring. Blue shows responsive material. Amber shows how far each part has moved. Leave the viewport to release the pressure.
3. Switch back to **Lit**. Press **F5** and walk through the edge of a patch while looking down. The stems lean away from the player, then return to their original shape. This works independently of wind.
4. To make a prop interact with plants, add **Plant volume** to it. Adjust the local base offset, radius, height and pressure. The upright cylinder follows the object, even if the mesh is hidden. Disable the entity to turn off the effect.

A walk recorded with **F8** includes plant motion. In **Sequencer → Lens**, choose **Keep walk and reframe camera** before editing the camera keys to film the same passage from the side. **Follow camera instead** removes the saved path and uses the new camera position. For a floating camera, turn off **Part plants on a walk**.

## Capture a walk

**F8** starts a recording. Walk a few metres, turn to look down and press **Esc**. A new take appears in **Sequencer**. Scrub the camera path to check that each contact appears on time. A take stores camera and footfall data. Arbitrary gameplay changes such as breaking objects require separate tracks to reproduce in a movie.

**File → Save recorded inputs** saves the controls from the latest F8 walk to a `.dlplay` file. **File → Replay inputs** drives the real player from the start of the current scene. The recorder stores movement, view changes, game buttons and keys used by game rules. It checks the ending position, active interaction, sequence, ground state and objective. A path blocked by an edit can now fail a replay even if a camera movie still looks correct. Press **Esc** to return to Studio. Recordings cover one scene and stay separate from saved camera tracks.

The included [Canopy input recording](../projects/Stillwater/Canopy.dlplay) uses twelve checkpoints. It plays through the three relay interactions and the full departure. To generate a timing report, run this in the Studio folder.

```powershell
.\dreamlight-cli.exe replay projects/Stillwater/Canopy.dlplay -o walk.json
```

Add `--snapshots proof` for a PNG at each checkpoint or `--trace timings.jsonl` for CPU submission time, optional GPU timestamps and geometry counts per tick. Add `--movie walk.mp4` to record the rendered game with its interface and an offline mix of the simulation's audio events. Run benchmarks separately so the encoder does not compete for CPU and GPU time.

The bundled sequences are indexed from zero in the CLI.

| Index | Take | Useful for |
| --- | --- | --- |
| 0 | Ridge walk | Forest composition, canopy movement and far detail |
| 1 | Departure | An animated cable car, sound cue and moving camera |
| 2 | Forest floor | Fine relief, small plants and trail edges |
| 3 | Boot tracks | Timed impressions and splashes from a recorded first-person walk |
| 4 | After rain | A pool viewed at ground level with dripping branches |

The following commands run in the extracted Studio folder. In a source checkout replace `.\dreamlight-cli.exe` with `.\target\release\dreamlight.exe`. An output folder without an MP4 extension stores numbered frames and audio. Encoding a movie requires `ffmpeg` on your path.

```powershell
.\dreamlight-cli.exe render --sequence 2 --time 7.75 --width 1920 --height 1080 -o trail.png
.\dreamlight-cli.exe render --sequence 3 --time 8.7 --view Pressure -o contacts.png
.\dreamlight-cli.exe record --sequence 1 --fps 60 -o departure.mp4
.\dreamlight-cli.exe record --sequence 1 --fps 24 -o departure-frames
```

### Keep a moving subject in focus

Scrub a take with a camera track. Shift-click the moving object and choose **Track this point in the shot**. The editor stores that spot in object coordinates, so a window or wheel stays in focus as its parent turns. Open **Sequencer → Lens** to change the point, focus offset and base aperture. Aperture keys still work. Zero **Aim weight** keeps the keyed camera rotation. Increase it to follow the subject with the camera as well.

Try **Departure**. Its focus follows the front window of Car 07. Choose **Manual** to restore the original keyed optics. **Focus at** in the sampler switches focus to a fixed key and preserves any aim tracking.

### Clear a path through generated foliage

Select the camera or moving object in **Sequencer** and choose **Clearance**. The contacts menu jumps to the first sampled intersection with each mesh. **Exclude generated instances** records exceptions for the colliding sites. Neighboring plants keep their locations. Hand-placed objects and locked populations remain in place and appear on the next check if they still block the track. Use Ctrl+Z to restore the whole group.

For a denser check, run the CLI from the Studio folder. This example saves a new scene beside the original and checks it again. Choose an unused destination name.

```powershell
.\dreamlight-cli.exe clearance projects/Stillwater/Canopy.dream --sequence 1 --track 0 --samples 241 --padding 0.025 --trim-to projects/Stillwater/Cleared.dream
```

The check samples track poses against static triangle geometry. It can miss contacts between samples, wind motion and moving obstacles. Review the animation and replay gameplay after editing.

## Change a shader

Open **View → Shader editor** or select **Shaders** in the drawer. Drag its top edge up to see more lines. The six files cover frame data, surfaces, lighting, post effects, fog and particles. The code applies to every scene open in this session.

1. Select **Post**, go to the end of `final_fs` and try replacing `return vec4f(c,1.);` with `return vec4f(c.bgr,1.);`. Press **Ctrl+Enter**. Red and blue change places in the 3D view. The editor itself keeps its colors.
2. Remove a closing parenthesis and apply again. Select the line in the error panel to find the typo. The last working renderer stays active until your fix compiles. **Revert** restores the last opened or exported source. Choose **Built-in** for the original look.
3. Use **Ctrl+S** in the shader drawer to export all six files to an empty directory. **Open** loads a trusted folder. **Watch** checks it about twice a second while the drawer is visible. Editing inside Studio stops the watcher to protect local changes. Export each version you want to keep.

Projects, packaged games and offline movies use the built-in renderer. To ship your own shaders, replace the corresponding files under `shaders` in a source checkout and rebuild the engine. Only compile WGSL you trust. An expensive shader can stall a graphics device even when compilation succeeds.

```powershell
.\dreamlight-cli.exe shaders MyShaders --init
# After editing the files
.\dreamlight-cli.exe shaders MyShaders
.\dreamlight-cli.exe render --shaders MyShaders --sequence 2 --time 7.75 -o candidate.png
.\dreamlight-cli.exe bench --shaders MyShaders --sequence 2 --frames 240 -o candidate.json
```

## Find a slow frame

1. Press **F9** in Studio or while playing inside Studio. The first frame includes an object report. Press **F7** to mark more frames as you move through the scene. **F9** finishes the recording. Leave Play to review it.
2. In **F2 → Trace**, choose your target frame rate. A gold line marks the budget. Blue bars show elapsed time, red bars show misses, and the green line tracks GPU time. Each column represents the slowest frame in its interval. Gold triangles locate marked frames.
3. Click or drag along the timeline. Choose a shorter window or use **Peak**, **Next spike** or **Next mark**. The middle column separates GPU work by pass. CPU submission includes scene updates, command encoding and interface work. CPU and GPU intervals can overlap.
4. Choose **Visit camera** to inspect the area in the open scene and **Return** to restore your previous view. This moves only the editor camera. Replaying the inputs also restores the motion of actors, weather and tracks.
5. At a mark, **By asset** groups objects that use the same model. Click an asset to select its largest contributor. **By object** keeps the individual layers separate. The rows count submitted triangles across detail levels and shadow maps. These counts help locate work. A single count cannot predict how long a shader will take.
6. Choose **Save** before starting a new recording. **Open** accepts both live captures and replay traces. The live recorder holds up to 18,000 frames with up to 256 object reports. Each report keeps the 1,024 heaviest rows.

![Studio's profiler showing grouped tree costs and a marked frame on the drive](profiler.png)

```powershell
.\dreamlight-cli.exe replay projects/Stillwater/Sedge.dlplay projects/Stillwater/Sedge.dream --trace Descent.jsonl --costs -o report.json
.\dreamlight-cli.exe snapshot projects/Stillwater/Sedge.dream --profile Descent.jsonl --tick 636 -o visit.png
```

Live timing includes presentation and time between frames. A six-slot readback pool collects GPU timestamps without waiting for the current frame. A busy pool or a device without timestamp support leaves the GPU reading blank. The replay command measures a synchronized offscreen game and HUD. Add `--costs` for object reports at checkpoints. Report collection takes some CPU time, so omit it for a release benchmark. The shorter form `--trace Descent.jsonl` still captures camera poses, checkpoints, frame totals and pass timings. Older traces without camera data support timing review.

## Check occlusion

Use **F2 → Frame → Clip leaf clusters** to compare drawing whole canopies with skipping the branches that lie outside each view. This affects large, rigid cutout meshes. It preserves the detail level set by the artist. The skipped count includes shadow draws. In the command line add `--whole-cutouts` to `bench`, `render` or `replay` to make the comparison. The trace records the savings in `sector_triangles`. A smaller triangle count can still cost more if the renderer has to issue many small draws.

In **F2 → Profiler**, compare **Depth-first terrain** with direct shading. Stand among ferns and then face an open field. The first setting submits the ground twice. On the first draw it records the distance to the surface. On the second draw, leaves and rocks have covered some of that ground, so only exposed pixels need the full material. The profiler includes the extra triangles in the total. The Low preset always shades directly.

Open **F2 → Profiler** and toggle **Cull hidden detail** while facing a wall, ridge or dense group of trees. Compare CPU, geometry and total time. The hidden count estimates how many objects the GPU omits after drawing solid surfaces. This option is off by default. Skipping distant objects can help in sheltered areas, while the extra depth pass can take longer than drawing them in open country.

## Grow a conifer

Select a generated tree, such as **Snag 132** in Canopy. Open **Model** to watch the crown against a plain backdrop. Changing a slider edits a recipe. **Grow** saves it and updates the selection. **Grow all** also updates the other uses of that family in this scene. Each recipe has a stable file name derived from its contents. An undo restores the previous reference.

- Set **Height** and **Radius** as ranges in metres. **Variants** controls how many trees share the recipe. **Seed** determines which shapes grow.
- Set **Crown base** as a fraction of total height, then choose the branch count, spread and foliage density. A sparse tree can have a full structure of dead wood.
- Under **Growth and bark**, control the lean of the trunk and the droop of branches independently. Change **Bend** to vary the path of the wood, **Side shoots** to add forks and **Spray size** to control individual clusters of needles. Set **Foliage** to zero for a bare winter silhouette. Set **Deadwood** to zero to remove broken lower limbs.
- On a redwood, **Bark cracks** deepens narrow fissures. **Furrows** shapes broader folds and **Root flare** sets the spread at the ground. **Branch collars** raises a ridge around the base of broken limbs. Inspect these controls with the light to one side of the trunk.
- **Bark** controls the main material. For deeper grooves, set **Bark relief** to `assets/materials/tree_bark_03` and click **Grow**. Check the silhouette at the base and the small ridges inside the splits. Choose **None** to remove the second scan.
- For a stand of generated trees, choose **Rooted** in the scatter contact settings. The base follows the slope while the crown stays upright. For low ground cover, raise **Distance taper** to shrink plants gradually at the outer edge of the draw range.
- Check medium and distant detail. Use **Animate** and the wind slider to preview motion. The preview wind has no effect on weather in the level. Rebake occlusion and reflections after changing a major part of the forest.

## Compare model detail

Select an object in the hierarchy and choose **Mesh → Inspect**, or open the **Model** tab and pick an object. The preview uses the materials and scale from that object and displays one example of an instance population. The editor keeps the preview camera, lights, temporary copies and playback separate from your scene.

- **Compare** draws full, medium and distant geometry in one lineup. The table lists triangle counts by material. Click a level in the table or toolbar for a closer look.
- Drag to turn the model. Shift-drag to pan, scroll to zoom and double-click to fit. The rotate button starts a turntable.
- Choose a light rig and switch between the shaded view, base color, normals, surface properties and shadow diagnostics. **Animate** runs the current clip and any material wind response. Use the step button for one frame at a time.
- Return to any other tab to view the scene. Inspector edits to the actual object still save and undo normally.

Try `.\dreamlight-cli.exe snapshot --panel model --select 173 -o hazel.png` to capture the comparison for the Canopy hazel.

## Shape loose material

Select **Shale flakes** in the Canopy hierarchy. In **Ground cover** choose **Live preview**. Studio opens the Model workspace on a separate work surface. The scale bar measures distances at the center of the specimen. Scroll to zoom in.

![A 35 mm pebble in Studio with six generated variations and the rounding control in use](pebbles.png)

1. Choose **Patch** to see a whole deposit, or **One piece** for a single example at the upper end of the length range. Pick any of the numbered thumbnails. A variant changes the arrangement and shapes while preserving the recipe. The full scene uses the entire set.
2. For **Gravel**, lower **Thickness** to split the rock into flatter pieces. **Rounding** changes how much of the rim is cut away and how smoothly the facets shade. **Iron stain** shifts the stone toward rusty browns. The **Runoff stones** layer has rounder pieces than the exposed shale.
3. Select **Needle drifts**. **Pairs** sets the chance of two needles sharing a base, **Twist** rolls each blade along its length, and **Dryness** shifts green tips toward copper. **Curl** bends the centerline. Compare the close and distant silhouettes with the detail controls.
4. Switch between **Saved** and **Draft** to see what changed. **Reset** restores the last generated recipe. **Generate** writes a reusable `.litter` asset and applies it to this object. **Update all** also redirects the other unlocked uses of that recipe in the current scene. Undo restores the earlier links. Save the scene to keep the change.

Thumbnails draw one at a time after you release the control. They show the unpainted geometry. The large view includes the object's material settings. Returning to the scene restores terrain contact, plant motion and surface deposits.

## Prepare a cutout mesh

To make a silhouette without painting a mask, start with a detailed mesh whose UVs cover the shape of the object. A card that is already rectangular will produce a rectangle. The command works offline on glTF or GLB files and needs no graphics device.

```powershell
.\dreamlight-cli.exe silhouette Plant.gltf --material Leaves --uv 0 --size 1024 -o coverage.png
```

This projects one raw UV set onto the first 0–1 tile, before material transforms. Omit `--material` to include the entire model. The PNG stores coverage in grayscale. For an exported low-poly version, name the mask `alpha.png` and place it beside a glTF with the leaf material set to MASK. Use the same UV layout on both versions. All cutout slots in that folder share this map.

The importer understands [KHR_texture_transform](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Khronos/KHR_texture_transform/README.md) on a shared UV set, including the coordinate override. All maps contributing to one material must use the same coordinates. Combine their UVs at export if the source has separate layouts.

For a custom level of detail, give the glTF primitive an `extras` entry such as `{"dreamlight_lods":[8,9]}`. Each number references an unsigned scalar index accessor in the same glTF. The triangles use the original vertex buffer, skin and material. Use one or two levels in decreasing triangle count. With one level Studio reuses it at the farthest distance. With none Studio builds lower-detail geometry automatically. Other viewers still have the full mesh.

To rebuild the sample forest from source, build the release CLI and run [the scan collector](../tools/collect_scans.py) followed by [the forest cooker](../tools/build_forest_library.py) with Python 3.11+, NumPy and meshoptimizer. Set `DREAMLIGHT_CLI` to the executable if it lives outside `target/release`.

## Fit textures into graphics memory

Press **F2** and select **Textures**. The largest material arrays appear first. Each line includes the dimensions, layer count, mip levels and memory used on the GPU. Hover the bar to see how large the full-precision version would be. Drag the drawer edge to see more rows.

1. Set the quality you want to ship and click **Cook High** or the corresponding button for your preset. The cooker runs in the background on a snapshot. **Cancel** preserves previously completed arrays.
2. When the job completes, enable **Use BC7** and click **Reload** to pick up new arrays. Toggle the checkbox to compare against original images. It reloads the project assets and can briefly interrupt the viewport.
3. Changing a file invalidates only arrays that use the changed content. Run the cooker again after editing the project. Other presets, missing blocks and incompatible GPUs use the source images. Close Studio before removing the optional `.dreamlight/blocks` directory to reclaim disk space.

**Build game** creates a compact download using the source images. To ship faster-loading arrays for a preset alongside those originals, build the package from the Studio folder and put it next to your exported game with the same name as the player executable.

```powershell
.\dreamlight-cli.exe cook projects/Stillwater/Canopy.dream --quality High -o Game.dlpak
.\dreamlight-cli.exe render Game.dlpak --textures resident.json -o compressed.png
.\dreamlight-cli.exe render Game.dlpak --originals -o original.png
```

## Build a start screen

![Canopy running the Sedge scene as a live backdrop](start.png)

1. Select **Player & camera** in the scene tree. Under **Start screen**, enable **Show before play in exported game**. Give the game a heading and an optional location. A blank heading uses the document name.
2. Enter a title and a short description for each choice. **This scene** uses the current document, including unsaved changes. Other choices reference saved `.dream` files in the project root. Move the preferred starting choice to the top with the arrow buttons.
3. **Rig time** sets the walking pose in seconds. **Pan** rotates the scene camera for the menu. The environment and local animation keep moving. Only looping ambience marked for autoplay is heard. The player begins with a fresh simulation at the destination's spawn.
4. Click **Preview** and try the mouse, wheel, arrow keys and **Enter**. **Esc** returns to Studio. **F5** plays the open document directly.
5. Build the game from the document with the start screen. The packager follows each link, includes each reachable file once and skips unrelated scenes. Keep scene names unique so recorded input can find the intended destination.

In the standalone player, **Esc** pauses. Use **Restart** to reset the route, **Settings** to change quality, resolution scale, volume, camera drift and mouse controls, or **Start screen** to switch routes. Use left and right arrows in settings and **Esc** to go back. Settings apply for the current session. **F11** switches fullscreen.

### Set the playable route and ending

In **Player & camera → Play area**, enable **Keep players on a path**. The first point starts at the spawn. Move the Studio camera and click **Add at view** to extend the path. The radius applies on both sides and around the ends. Keep the spawn inside the path with enough room for the character. The same path limits a linked walker. The editor camera can still inspect the entire landscape.

In **Objective**, enable **Point to off-screen objectives** to guide players to the closest available scoring interaction. A scripted guide takes priority. Enter a **Finish screen** title for a game that ends when the goal is met. Leave it empty to keep playing. Canopy waits for the cable car departure, including an **Enter** skip. Sedge settles the chase camera toward the scene camera's heading. A new press of **Enter** opens the selected choice. The next trip follows the order on the start screen.

### Capture the start screen

Capture the live views and replay the second route from the same build. Entry numbers start at zero on the command line.

```powershell
.\dreamlight-cli.exe snapshot MyBuild/Game.dlpak --menu 0 -o ridge.png
.\dreamlight-cli.exe snapshot MyBuild/Game.dlpak --menu 1 -o sedge.png
.\dreamlight-cli.exe snapshot MyBuild/Game.dlpak --menu 2 -o night-shift.png
.\dreamlight-cli.exe replay projects/Stillwater/Sedge.dlplay MyBuild/Game.dlpak -o survey.json
```

## Check and share a game

In **Profiler → Objects**, select an expensive row to find its settings. The shadow columns show work on the current frame. A reused shadow map costs zero submissions that frame. Frame timing includes GPU counters on devices that expose timestamps.

Choose **Build** and select a parent folder. Studio saves the scene, gathers reachable files, verifies the packed project and makes a new folder with a player, a matching `.dlpak` and license files. Copy the entire folder. Keep the executable and package stems identical. The player unpacks to a temporary directory while running. Plan for free space for the expanded content.

```powershell
.\dreamlight-cli.exe check projects/Stillwater/Canopy.dream
.\dreamlight-cli.exe export projects/Stillwater/Canopy.dream -o MyBuild
.\dreamlight-cli.exe check MyBuild/Game.dlpak
.\MyBuild\Game.exe
```

Include the notices and rights for assets you add. Source builds can generate the dependency notices with `python tools/notices.py -o target/release/THIRD-PARTY.txt` before exporting. A project can be edited entirely offline after the tools and content are on disk.
