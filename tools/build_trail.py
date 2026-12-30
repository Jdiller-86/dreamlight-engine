"""Build the three runs of safety cable on the Stillwater trail.

blender --background --factory-startup --python tools/build_trail.py
Survey points are (east, elevation at the post, south, cap above ground).
Run origins keep each guard editable as a single piece in Studio.
"""
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_canopy import *

pine = paint("Spruce enamel", (.015, .077, .067), .14, .54)
gold = paint("Road marking", (.989, .523, .091), .26, .44, .15)
paper = paint("Sign lettering", (.983, .973, .863), .24, .53, .18)
strands = paint("Galvanised wire", (.216, .222, .186), .73, .48)
cap = paint("Japanned steel", (.059, .062, .056), .6, .58)


def crest(x, y, z):
    # The same sun and three reflections as the start screen.
    disc((x, y, z + .028), FRONT, .044, .003, gold)
    v = []
    for i in range(25):
        a = i * pi / 24
        for r in (.113, .132):
            v.append((x + r*cos(a), y, z - .015 + r*sin(a)))
    mesh = bpy.data.meshes.new("Sunrise")
    mesh.from_pydata(v, [], [(i, i+1, i+3, i+2) for i in range(0, 48, 2)])
    mesh.update()
    obj = bpy.data.objects.new("Crest", mesh)
    ctx.collection.objects.link(obj)
    finish(obj, gold)
    for k, w in enumerate((.316, .212, .115)):
        box((x, y, z - .022 - k*.041), (w, .004, .017), gold, .002)


def sign(x, y, z):
    # Local -Y faces the trail. Leave a millimetre between paint and
    # metal so lettering remains clear even when looking along the face.
    start = len(parts)
    for h in (-.18, .18):
        box((0, -.094, h), (.96, .051, .047), cap, .003)
        for dx in (-.09, .09):
            disc((dx, 0, h), FRONT, .008, .236, steel, 0, 8)
            disc((dx, .097, h), FRONT, .018, .008, steel, 0, 10)
            disc((dx, .107, h), FRONT, .013, .012, patina, 0, 6)
        box((0, .083, h), (.215, .019, .051), patina, .004)
    box((0, -.143, 0), (1.389, .051, .574), cap, .024)
    box((0, -.163, 0), (1.371, .031, .555), cream, .015)
    box((0, -.1747, 0), (1.344, .015, .529), pine, .007)
    crest(-.442, -.186, .058)
    letters("STILLWATER", (-.442, -.186, -.137), .05, paper)
    box((-.239, -.185, 0), (.006, .004, .392), cream)
    letters("RIDGE", (-.024, -.186, .069), .091, paper)
    letters("STATION", (-.024, -.186, -.064), .069, paper)
    letters("07", (.39, -.186, .008), .42, gold).data.resolution_u = 8
    for dx in (-.623, .623):
        for h in (-.22, .22):
            disc((dx, -.183, h), FRONT, .015, .005, cap, 0, 12)
            disc((dx, -.187, h), FRONT, .01, .007, steel, .001, 6)
    pivot = Matrix.Translation((x, y, z)) @ Matrix.Rotation(pi + .13, 4, 'Z')
    ctx.view_layer.update()
    for o in parts[start:]:
        o.matrix_world = pivot @ o.matrix_world


def timber(x, y, top, width, height, rng):
    o = box((x, y, top-height/2), (width, width, height), cork, .008)
    mesh = o.data
    uv = mesh.uv_layers.active
    shift = rng.random()
    for face in mesh.polygons:
        row = rng.randrange(13)
        for i in face.loop_indices:
            v = mesh.vertices[mesh.loops[i].vertex_index].co
            a = v.z if abs(face.normal.z) < .5 else v.y
            b = v.x if abs(face.normal.x) < .5 else v.y
            uv.data[i].uv = (shift+a/1.8, 1-row/13-b*.68/1.8)


def guard(name, origin, posts):
    rng = Random(153)
    last = None
    for east, h, south, height in posts:
        x, y = east-origin[0], origin[2]-south
        z = h-origin[1]
        tall = height > 1.5
        top = z+height
        w = .15 if tall else rng.uniform(.116, .14)
        timber(x, y, top, w, height + .65, rng)
        box((x, y, top), (w+.019, w+.019, .055), cap, .006)
        box((x, y, top+.024), (w+.028, w+.028, .013), patina, .005)
        box((x, y, top-.108), (w+.003, w+.003, .051), yellow, .001)
        box((x, y, top-.151), (w+.004, w+.004, .012), cream, .001)
        if tall:
            sign(x, y, top-.42)
        anchor = z + (.861 if tall else height-.264)
        for m in (0, .461):
            k = anchor-m
            box((x, y, k), (w+.013, w+.013, .075), patina, .005)
            for s in (-1, 1):
                disc((x+(w/2+.009)*s, y, k), X, .014, .009, steel, 0, 6)
            if last:
                a, b, c = last
                depth = rng.uniform(.058, .11)
                cable([(a, b, c-m), ((x+a)/2, (y+b)/2, (c+anchor)/2-m-depth),
                       (x, y, k)], .013, strands)
                axis = Vector((a-x, b-y, c-anchor)).normalized()
                for p, d in [(Vector((x, y, k)), axis), (Vector((a, b, c-m)), -axis)]:
                    rod(p+d*.045, p+d*.146, .023, cap, .002, 8)
                    rod(p+d*.126, p+d*.137, .025, pale, 0, 8)
        last = (x, y, anchor)
    assembly(name.replace("_", " ").title())
    save(name)


if __name__ == "__main__":
    guard("trailhead", (0, 0, 3), [
        (-2.23, 1.4, 1.41, 1.02), (-1.51, 1.00, 2.63, 1.09),
        (-.39, .13, 3.27, 1.985), (.94, -.6, 3.41, 1.21),
        (2.34, -.95, 2.84, 1.14), (3.49, -.43, 1.07, 1.13)])
    guard("ravine_guard", (2, 1, -8), [
        (2.88, .66, -2.53, 1.05), (2.40, .78, -4.65, 1.13),
        (2.04, .50, -6.56, 1.20), (1.94, .97, -8.69, 1.16),
        (2.15, 1.28, -10.73, 1.10), (2.67, 2.27, -12.66, 1.09)])
    guard("platform_guard", (4, 3, -16), [
        (3.93, 3.08, -14.69, 1.04), (4.86, 2.93, -16.13, 1.19),
        (4.11, 3.07, -17.54, 1.17), (3.46, 3.10, -18.08, 1.08)])
