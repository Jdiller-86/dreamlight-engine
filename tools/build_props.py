"""Original field instruments for Stillwater. Rebuild with Blender 5 in background mode.

    blender --background --factory-startup --python tools/build_props.py

The meshes, material colors, decals and rotor animation are authored here. All dimensions are metres.
"""
from math import cos, sin, pi, tau, sqrt
from pathlib import Path

import bpy
from mathutils import Vector, Matrix
from mathutils.bvhtree import BVHTree
from mathutils.noise import noise

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "projects" / "Stillwater" / "assets" / "instruments"
OUT.mkdir(parents=True, exist_ok=True)
ctx = bpy.context
ops = bpy.ops
Z = Vector((0, 0, 1))
FRONT = Vector((0, -1, 0))
ZERO = Vector((0, 0, 0))
X = Vector((1, 0, 0))
Y = Vector((0, 1, 0))
ops.wm.read_factory_settings(use_empty=True)
ctx.scene.render.fps = 60
ctx.scene.frame_start = 1
ctx.scene.frame_end = 61

def paint(label, albedo, metal=0, rough=0.4, emission=0):
    material = bpy.data.materials.new(label)
    bsdf = material.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*albedo, 1)
    bsdf.inputs["Metallic"].default_value = metal
    bsdf.inputs["Roughness"].default_value = rough
    if emission:
        bsdf.inputs["Emission Color"].default_value = (*albedo, 1)
        bsdf.inputs["Emission Strength"].default_value = emission
    return material

coal = paint("Basalt rubber", (0.022, 0.025, 0.032), 0.03, 0.68)
steel = paint("Blasted steel", (0.33, 0.37, 0.4), 0.88, 0.33)
dark = paint("Anodized alloy", (0.072, 0.091, 0.104), 0.68, 0.37)
ivory = paint("Limestone enamel", (0.85, 0.82, 0.69), 0.25, 0.33)
orange = paint("Burnt orange", (0.88, 0.147, 0.011), 0.23, 0.345)
ochre = paint("Safety yellow", (0.99, 0.495, 0.026), 0.2, 0.36)
copper = paint("Copper", (0.5, 0.235, 0.09), 0.8, 0.27)
optic = paint("Optical glass", (0.01, 0.06, 0.084), 0.52, 0.14)
led = paint("Glacier LED", (0.097, 0.727, 1), 0, 0.19, 5.2)
hot = paint("Signal LED", (1, 0.127, 0.019), 0, 0.25, 4.7)
white = paint("Instrument LED", (0.67, 0.94, 1), 0, 0.18, 7.3)
parts = []

def finish(o, material, bevel=0, name=None):
    o.name = name or material.name
    o.data.materials.append(material)
    if bevel > 0:
        mod = o.modifiers.new("Rolled edges", "BEVEL")
        mod.width = bevel
        mod.segments = 3 if bevel >= 0.009 else 2
        mod.limit_method = "ANGLE"
        mod.harden_normals = True
        o.modifiers.new("Face normals", "WEIGHTED_NORMAL")
    parts.append(o)
    return o

def box(pos, dims, material, bevel=0.0, rotation=(0, 0, 0)):
    ops.mesh.primitive_cube_add(size=1, location=pos)
    o = ctx.object
    o.data.transform(Matrix.Diagonal(Vector((*dims, 1.))))
    o.rotation_euler = rotation
    return finish(o, material, bevel)

def rod(a, b, radius, mat=steel, bevel=0, sides=20, top=None):
    a, b = Vector(a), Vector(b)
    diff = b - a
    ops.mesh.primitive_cone_add(vertices=sides, radius1=radius, radius2=radius if top is None else top,
                                depth=diff.length, location=(a+b)/2)
    o = ctx.object
    o.rotation_euler = diff.to_track_quat('Z', 'Y').to_euler()
    for poly in o.data.polygons:
        poly.use_smooth = len(poly.vertices) == 4
    return finish(o, mat, bevel)

def disc(pos, normal, radius, depth, mat, bevel=0, sides=32):
    return rod(Vector(pos)-normal*depth/2, Vector(pos)+normal*depth/2, radius, mat, bevel, sides)

def ring(pos, normal, radius, thickness, mat, segments=36):
    ops.mesh.primitive_torus_add(major_segments=segments, minor_segments=8, major_radius=radius,
                                 minor_radius=thickness, location=pos)
    o = ctx.object
    o.rotation_euler = normal.to_track_quat('Z','Y').to_euler()
    for poly in o.data.polygons:
        poly.use_smooth = True
    return finish(o, mat)

def cable(points, width, mat):
    data = bpy.data.curves.new("Cable", "CURVE")
    data.dimensions = '3D'
    data.bevel_depth = width
    data.bevel_resolution = 1
    data.resolution_u = 5
    path = data.splines.new("BEZIER")
    path.bezier_points.add(len(points)-1)
    for p, target in zip(path.bezier_points, points):
        p.co = target
        p.handle_left_type = p.handle_right_type = 'AUTO'
    o = bpy.data.objects.new("Line", data)
    ctx.collection.objects.link(o)
    return finish(o, mat)

def letters(body, pos, size, mat):
    data = bpy.data.curves.new("Label", "FONT")
    data.body = body
    data.size = size
    data.space_character = 1.13
    data.align_x = "CENTER"
    data.align_y = "CENTER"
    data.resolution_u = 3
    o = bpy.data.objects.new("Marking", data)
    ctx.collection.objects.link(o)
    o.location = pos
    o.rotation_euler[0] = pi/2
    return finish(o, mat)

def assembly(name, pivot=ZERO, bake=True):
    # Resolve bevels and type to polygon soup in one pass, then join by material.
    ctx.view_layer.update()
    deps = ctx.evaluated_depsgraph_get()
    converted = []
    for obj in parts:
        evaluation = obj.evaluated_get(deps)
        data = bpy.data.meshes.new_from_object(evaluation, depsgraph=deps)
        data.transform(Matrix.Translation(-pivot) @ obj.matrix_world)
        o = bpy.data.objects.new("Component", data)
        ctx.collection.objects.link(o)
        converted.append(o)
    for o in parts:
        bpy.data.objects.remove(o, do_unlink=True)
    parts.clear()
    ops.object.select_all(action='DESELECT')
    for o in converted:
        o.select_set(True)
    ctx.view_layer.objects.active = converted[0]
    ops.object.join()
    obj = ctx.object
    obj.location = pivot
    obj.name = name
    mesh = obj.data
    if bake:
        mesh.update()
        vertices = [v.co.copy() for v in mesh.vertices]
        triangles = [tuple(p.vertices) for p in mesh.polygons]
        bvh = BVHTree.FromPolygons(vertices, triangles)
        colors = mesh.color_attributes.new(name="COLOR_0", type="BYTE_COLOR", domain="POINT")
        n = 15
        rays = [(sqrt((j+0.5)/n), j*2.399963) for j in range(n)]
        for v in mesh.vertices:
            normal = v.normal
            u = normal.orthogonal().normalized()
            tangent = normal.cross(u)
            start = v.co+normal*0.0011
            openness = 0
            for r, a in rays:
                direction = (u*cos(a)+tangent*sin(a))*r+normal*sqrt(1-r*r)
                distance = bvh.ray_cast(start, direction, 0.18)[3]
                openness += min(1, distance*11) if distance is not None else 1
            ao = (0.46+0.54*openness/n)*(0.945+0.084*noise(v.co*18)+0.085*noise(v.co*3))
            colors.data[v.index].color = (ao, ao, ao, 1)
    return obj

def save(key, animated=False):
    path = OUT / f"{key}.glb"
    ctx.scene.frame_set(1)
    ops.export_scene.gltf(filepath=str(path), export_format="GLB", export_yup=True, export_normals=True,
                          export_animations=animated, export_frame_range=True, export_animation_mode="SCENE",
                          export_vertex_color="ACTIVE", export_all_vertex_colors=False)
    print(f"Wrote {path.name}   {path.stat().st_size:,} bytes")
    ops.object.select_all(action='SELECT')
    ops.object.delete()

def beacon():
    # Three independent top pivots, sliding pistons and flat swivel pads.
    # The node origins are the mechanical joints read by the mount solver.
    for i, a in enumerate((-pi/6, pi/2, 7*pi/6)):
        d = Vector((cos(a),sin(a),0))
        tangent = Z.cross(d)
        top = d*0.135 + Z*1.08
        bottom = d*0.56
        pivot = bottom+Z*0.104
        mix = lambda f: pivot.lerp(top,f)
        key = str(i+1)
        for h, radius, width, material in [
                (.014, .108, .028, coal), (.025, .112, .013, dark),
                (.036, .106, .013, steel), (.047, .092, .014, orange),
                (.054, .071, .012, dark), (.066, .054, .024, steel),
                (.076, .052, .012, coal)]:
            disc(bottom+Z*h, Z, radius, width, material, .002, 32)
        for j in range(6):
            angle = a+tau*j/6
            at = bottom+X*(.082*cos(angle))+Y*(.082*sin(angle))
            disc(at+Z*.054,Z,.008,.012,dark,.001,6)
            disc(at+Z*.061,Z,.004,.003,steel,.0007,6)
        assembly("Shoe."+key,bottom)
        # Rounded trunnion and safety rings on the polished lower rod.
        rod(mix(.0),mix(.628),.031,steel,.003)
        disc(pivot,tangent,.043,.086,dark,.007,24)
        for side in (-1,1):
            disc(pivot+tangent*(side*.044),tangent,.029,.013,steel,.002,16)
            disc(pivot+tangent*(side*.053),tangent,.018,.011,coal,.002,6)
        rod(mix(.044),mix(.091),.037,dark,.003,20)
        for t in [.051,.073,.095]:
            rod(mix(t),mix(t+.007),.038,steel,.001,16)
        for j in range(21):
            t=.128+.022*j
            r=.032 if j%5 else .033
            rod(mix(t),mix(t+.0028),r,dark,0,16)
        assembly("Slide."+key,pivot)
        # The upper outer barrel never stretches. The inner rod moves in it.
        rod(mix(.345),mix(.968),.054,orange,.006,16,.066)
        rod(mix(.332),mix(.364),.052,dark,.002,20)
        rod(mix(.327),mix(.337),.044,steel,.001,20)
        for t,w in [(.373,.059),(.464,.064),(.886,.072)]:
            rod(mix(t-.019),mix(t+.019),w,coal,.004,20)
        for t in (.61,.66):
            rod(mix(t),mix(t+.026),.062,ivory,0,20)
        for side in (-1,1):
            rod(mix(.465)+tangent*(.059*side),mix(.881)+tangent*(.059*side),.009,dark,0,10)
            disc(top+tangent*(side*.082),tangent,.068,.025,coal,.004,20)
            disc(top+tangent*(side*.10),tangent,.035,.014,steel,.0015,6)
            disc(top+tangent*(side*.11),tangent,.014,.011,dark,.001,6)
            disc(mix(.47)+tangent*(side*.069),tangent,.027,.02,steel,.002,14)
            disc(mix(.47)+tangent*(side*.083),tangent,.014,.009,dark,.001,6)
        box(top,(.175,.139,.185),dark,.016,(0,0,a))
        assembly("Sleeve."+key,top)
    rod((0,0,0.46),(0,0,1.25),0.063,dark,0.008)
    for height,radius,depth,mat in [
        (0.495,0.087,0.11,coal),(0.67,0.096,0.066,steel),(0.78,0.083,0.095,orange),
        (0.878,0.094,0.065,led),(0.962,0.149,0.137,coal),(1.061,0.205,0.125,orange),
        (1.14,0.19,0.048,steel),(1.193,0.172,0.061,dark),(1.218,0.163,0.015,led),
        (1.26,0.185,0.075,coal)]:
        disc((0,0,height),Z,radius,depth,mat,0.005)
    for i in range(6):
        ring((0,0,0.93+i*0.018),Z,0.146,0.009,dark)
    cable([(-0.14,-0.08,1.43),(-0.29,-0.17,1.18),(-0.20,-0.30,0.82),(0.04,-0.18,0.70),(0.03,0,0.69)],0.013,coal)
    cable([(0.18,0.03,1.4),(0.38,-0.042,1.2),(0.26,-0.15,0.98),(0.18,-0.1,1.04)],0.016,copper)
    box((0,0,1.469),(0.554,0.408,0.395),orange,0.063)
    box((0,0.018,1.46),(0.578,0.12,0.383),coal,0.032)
    box((0,0.154,1.46),(0.492,0.146,0.34),dark,0.03)
    box((0,-0.194,1.469),(0.474,0.072,0.329),ivory,0.029)
    box((-0.055,-0.231,1.468),(0.285,0.05,0.278),dark,0.018)
    center = Vector((-0.057,-0.244,1.475))
    for distance,radius,depth,mat in [
        (0.017,0.138,0.085,coal),(0.056,0.129,0.044,steel),(0.079,0.111,0.047,dark),
        (0.102,0.092,0.026,optic),(0.116,0.068,0.019,led),(0.128,0.041,0.01,white)]:
        disc(center+FRONT*distance,FRONT,radius,depth,mat,0.004,48)
    ring(center+FRONT*0.095,FRONT,0.113,0.008,led)
    ring(center+FRONT*0.119,FRONT,0.086,0.006,steel)
    for i in range(12):
        a = tau*i/12
        disc(center+Vector((sin(a)*0.121,-0.08,cos(a)*0.121)),FRONT,0.006,0.006,coal,0,6)
    box((0.15,-0.232,1.521),(0.106,0.023,0.116),coal,0.01)
    for i in range(3):
        box((0.151,-0.246,1.553-i*0.028),(0.067,0.005,0.011),led if i<2 else hot,0.001)
    letters("04",(0.15,-0.232,1.402),0.095,dark)
    letters("D L S",(0.148,-0.232,1.357),0.022,dark)
    for x in (-0.206,0.207):
        for z in (1.341,1.596):
            disc((x,-0.232,z),FRONT,0.008,0.013,steel,0.001,6)
    for side in (-1,1):
        x = side*0.272
        box((x,0.04,1.455),(0.052,0.328,0.23),dark,0.014)
        for j in range(7):
            box((x+0.025*side,0.04,1.364+j*0.028),(0.022,0.28,0.013),steel,0.003)
        cable([(x,-0.12,1.39),(x+0.058*side,-0.12,1.44),(x+0.058*side,-0.12,1.595),(x,-0.12,1.63)],0.017,coal)
    box((0,0,1.66),(0.495,0.359,0.045),ivory,0.016)
    for x in (-0.125,0.125):
        box((x,0,1.694),(0.038,0.097,0.082),coal,0.008)
    box((0,0,1.737),(0.301,0.089,0.037),dark,0.009)
    rod((0.209,0.16,1.62),(0.237,0.16,1.996),0.014,coal,0.001,12,0.007)
    rod((0.237,0.16,1.996),(0.242,0.16,2.031),0.009,hot,0.001,12)
    assembly("Aurora • field receiver")
    save("field_receiver")

def cargo():
    box((0,0,0.191),(0.85,0.545,0.372),dark,0.039)
    box((0,0,0.216),(0.829,0.56,0.304),orange,0.03)
    box((0,0,0.337),(0.86,0.575,0.061),coal,0.012)
    box((0,0,0.395),(0.861,0.564,0.093),orange,0.016)
    box((0,0,0.437),(0.67,0.39,0.042),dark,0.013)
    for i in range(5):
        box((0,-0.146+0.073*i,0.458),(0.494,0.04,0.014),steel,0.005)
    for side in (-1,1):
        x=side*0.387
        for y in (-0.244,0.244):
            box((x,y,0.248),(0.127,0.124,0.484),coal,0.016)
            box((x,y,0.085),(0.148,0.134,0.145),dark,0.016)
            box((x,y,0.439),(0.144,0.14,0.103),dark,0.016)
            box((x,y,0.468),(0.11,0.099,0.06),steel,0.01)
            disc((x,y,0.498),Z,0.028,0.004,coal,0,12)
        box((0.43*side,0,0.184),(0.04,0.338,0.185),coal,0.012)
        rod((0.471*side,-0.139,0.23),(0.471*side,0.139,0.23),0.022,steel,0.006)
        for y in (-0.132,0.132):
            box((0.456*side,y,0.237),(0.064,0.037,0.069),dark,0.004)
        for y in (-0.29,0.29):
            box((0.225*side,y,0.264),(0.094,0.037,0.208),coal,0.009)
            box((0.225*side,y*1.067,0.289),(0.073,0.024,0.118),steel,0.006)
            box((0.225*side,y*1.074,0.25),(0.058,0.041,0.032),ochre,0.004)
        for x in (-0.31,-0.156,0.156,0.31):
            box((x,side*0.286,0.18),(0.037,0.018,0.201),orange,0.005)
    box((0,-0.282,0.211),(0.251,0.012,0.139),ivory,0.007)
    letters("S - 1 7",(0,-0.289,0.225),0.066,dark)
    letters("FIELD SUPPLY",(0,-0.289,0.168),0.023,dark)
    box((0,-0.288,0.398),(0.33,0.008,0.052),coal)
    for i in range(-3,4):
        box((i*0.044,-0.294,0.398),(0.021,0.006,0.049),ochre,0,(0,0.43,0))
    assembly("Rainproof supply case")
    save("supply_case")

def drone():
    box((0,0,0),(0.466,0.566,0.183),dark,0.066)
    box((0,-0.073,0.066),(0.423,0.533,0.152),ivory,0.051)
    box((0,-0.086,0.128),(0.149,0.478,0.043),orange,0.013)
    box((0,0.228,0.019),(0.267,0.199,0.173),orange,0.011)
    for i in range(5):
        box((0,0.174+0.03*i,0.11),(0.202,0.012,0.02),coal,0.002)
    disc((0,-0.182,-0.095),Z,0.118,0.066,steel,0.003)
    box((0,-0.221,-0.159),(0.217,0.181,0.148),coal,0.027)
    for y, radius, mat in [(-0.312,0.08,dark),(-0.341,0.069,steel),(-0.37,0.055,optic),(-0.394,0.029,led)]:
        disc((0,y,-0.157),FRONT,radius,0.048,mat,0.004)
    ring((0,-0.393,-0.157),FRONT,0.05,0.006,led)
    hubs=[]
    for side in (-1,1):
        disc((side*0.133,-0.335,0.068),FRONT,0.027,0.024,led,0.002)
        for end in (-1,1):
            a=Vector((side*0.132,end*0.118,0.002))
            b=Vector((side*0.45,end*0.406,0.064))
            hubs.append(b)
            rod(a,b,0.041,dark,0.004,10)
            rod(a.lerp(b,0.47),a.lerp(b,0.8),0.048,orange,0.004,10)
            rod(a+Z*0.045,b+Z*0.02,0.015,steel,0.001,12)
            disc(b,Z,0.076,0.18,coal,0.006)
            disc(b+Z*0.042,Z,0.081,0.056,orange,0.006)
            disc(b-Z*0.082,Z,0.067,0.023,led if end<0 else hot,0.005)
            ring(b+Z*0.124,Z,0.309,0.014,dark,48)
            for j in range(3):
                d = Vector((sin(j*tau/3+0.1),cos(j*tau/3+0.1),0))
                rod(b+Z*0.023,b+Z*0.12+d*0.308,0.009,dark,0,8)
            rod(a,a+Vector((side*0.087,end*0.093,-0.274)),0.018,steel,0,12)
        rod((side*0.219,-0.306,-0.274),(side*0.219,0.306,-0.274),0.022,coal,0.006)
    letters("03",(0,-0.342,0.061),0.075,coal)
    assembly("Moth • survey aircraft")
    for i,hub in enumerate(hubs):
        pivot=hub+Z*0.126
        disc(pivot,Z,0.061,0.055,steel,0.004,16)
        disc(pivot+Z*0.018,Z,0.043,0.032,orange,0.004,16)
        for side in (-1,1):
            tilt=(0.122*side,0,0)
            box(pivot+X*(0.166*side),(0.234,0.05,0.013),coal,0.006,tilt)
            box(pivot+X*(0.256*side),(0.021,0.053,0.017),ochre,0.002,tilt)
        motor=assembly(f"Rotor {i+1}",pivot,bake=False)
        for frame in range(1,62,3):
            motor.rotation_euler.z=4.0*tau*(frame-1)/60*(1 if i in [0,3] else -1)
            motor.keyframe_insert(data_path="rotation_euler", index=2, frame=frame)
    save("survey_drone", True)

if __name__ == "__main__":
    import sys
    beacon()
    if '--receiver-only' not in sys.argv:
        cargo()
        drone()
