"""Build the Canopy cable tram, station and wire span in metres.
Run with blender --background --factory-startup --python tools/build_canopy.py.
Local X is the track, -Y faces the forest trail, Z up.
"""
from pathlib import Path
from random import Random
import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_props import *

# Powder-coated, sun-faded sheet steel, a zinc roof and tinted glass in rubber gaskets.
cream = paint("Bone enamel", (0.65,0.588,0.425),0.22,0.51)
pale = paint("Lacquered zinc", (0.465,0.493,0.443),0.65,0.46)
patina = paint("Waxed iron", (0.133,0.127,0.101),0.6,0.57)
rail = paint("Handrail", (0.20,0.186,0.15),0.54,0.57)
sea = paint("Storm blue", (0.074,0.16,0.16),0.35,0.49)
glazing = paint("Insulated glass", (0.055,0.127,0.145),0.012,0.089)
glazing.node_tree.nodes.get("Principled BSDF").inputs["Alpha"].default_value=0.34
glazing.surface_render_method="BLENDED"
linen = paint("Worn leather", (0.21,0.067,0.024),0,0.76)
inside = paint("Interior enamel", (0.56,0.493,0.351),0.07,0.65)
sole = paint("Resin mat", (0.036,0.047,0.046),0.02,0.72)
rust = paint("Oxide", (0.312,0.093,0.035),0.45,0.65)
signal = paint("Vermilion", (0.73,0.111,0.022),0.22,0.42)
yellow = paint("Primer", (0.72,0.32,0.046),0.23,0.435)
lamp = paint("Tungsten", (1,0.57,0.19),0,0.26,3.2)
cork = paint("Timber", (0.26,0.135,0.059),0,0.88)
tire = paint("Rubber", (0.021,0.021,0.018),0.025,0.93)
red = paint("Deep oxide", (0.197,0.028,0.012),0.37,0.61)

def shell(levels,mat,bevel=0,open_top=False,open_bottom=False):
    v=[]
    for z,w,d,r in levels:
        v.extend([(w-r,-d,z),(w,-d+r,z),(w,d-r,z),(w-r,d,z),(-w+r,d,z),(-w,d-r,z),(-w,-d+r,z),(-w+r,-d,z)])
    f=[]
    if not open_bottom:
        f.append(tuple(range(7,-1,-1)))
    if not open_top:
        f.append(tuple(range(len(v)-8,len(v))))
    for layer in range(len(levels)-1):
        for j in range(8):
            lo=layer*8+j
            hi=layer*8+(j+1)%8
            f.append((lo,hi,hi+8,lo+8))
    mesh=bpy.data.meshes.new("Folded panel")
    mesh.from_pydata(v,[],f)
    mesh.update()
    o=bpy.data.objects.new("Enclosure",mesh)
    ctx.collection.objects.link(o)
    return finish(o,mat,bevel)

def spar(a,b,w,h,material,bevel=0.007):
    a,b=Vector(a),Vector(b)
    delta=b-a
    o=box((a+b)/2,(w,h,delta.length),material,bevel)
    o.rotation_euler=delta.to_track_quat('Z','Y').to_euler()
    return o

def interior():
    # Contrasting interior sill, sealed floor, two benches and a route chart.
    shell([(1.115,1.072,.723,.191),(1.273,1.228,.871,.206),(1.99,1.267,.886,.197)],inside,.012,True)
    shell([(1.211,1.158,.81,.184),(1.237,1.181,.829,.191)],sole,.004)
    for j in range(14):
        box((-.716+.11*j,0,1.241),(.015,1.646,.01),coal)
    for s in (-1,1):
        box((s*.956,0,1.487),(.386,1.263,.457),sea,.022)
        box((s*.947,0,1.715),(.501,1.332,.101),linen,.043)
        box((s*1.159,0,1.971),(.103,1.324,.496),linen,.045,(0,.103*s,0))
        for j in range(-2,3):
            box((s*1.09,j*.24,1.982),(.024,.012,.388),rust,.004,(0,.103*s,0))
        for y in (-.58,.58):
            rod((s*1.205,y,1.71),(s*1.117,y,2.298),.023,pale,0,12)
        rod((s*1.117,-.58,2.298),(s*1.117,.58,2.298),.021,pale,0,12)
        for x in (-1,1):
            # Cabin floor-to-ceiling stanchions and rolled edge of the window rubber.
            rod((x*.677,s*.579,1.241),(x*.677,s*.579,3.109),.025,yellow,0,12)
            disc((x*.677,s*.579,3.085),Z,.066,.048,patina,0,12)
            disc((x*.677,s*.579,1.287),Z,.05,.082,patina,0,12)
            for z in (1.84,2.483):
                rod((x*.677,s*.579,z),(x*.677,s*.922,z),.019,rail,0,12)
        box((0,s*.917,2.026),(2.199,.054,.049),tire,.009)
        box((0,s*.969,3.082),(2.346,.05,.074),tire,.011)
        box((s*1.277,0,2.035),(.05,1.484,.063),tire,.009)
        box((s*1.389,0,3.084),(.054,1.582,.06),tire,.009)
        box((s*1.25,0,2.006),(.12,1.418,.044),patina,.008)
        box((0,s*.901,2.006),(2.22,.11,.055),patina,.007)
        # Webbing and hand loops suspended on brushed steel bars.
        rod((-1.09,s*.338,3.05),(1.09,s*.338,3.05),.023,pale,0,14)
        for j in range(3):
            x=(j-1)*.497+.127*s
            disc((x,s*.338,3.05),X,.032,.059,patina,0,12)
            box((x,s*.338,2.956),(.038,.013,.199),linen)
            ring((x,s*.338,2.783),Y,.085,.014,yellow,18)
        box((s*.61,0,3.077),(.114,.65,.068),patina,.009)
        box((s*.61,0,3.034),(.072,.58,.029),lamp,.009)
    box((0,.928,2.854),(.689,.071,.377),sea,.014)
    box((0,.889,2.854),(.637,.016,.326),inside,.006)
    letters("NORTH RIDGE",(0,.876,2.94),.056,patina)
    box((0,.876,2.81),(.512,.007,.012),red)
    for k in range(3):
        disc((-.239+k*.239,.871,2.81),Y,.025,.007,red,0,10)
        disc((-.239+k*.239,.864,2.81),Y,.014,.007,cream,0,10)

def cabin():
    shell([(1.06,1.08,0.73,0.185),(1.29,1.25,0.895,0.225),(1.97,1.306,0.925,0.212)],cream,0.026,True)
    shell([(0.99,1.074,0.729,0.185),(1.13,1.151,0.79,0.208)],sea,0.018)
    shell([(1.25,1.247,0.899,0.216),(1.42,1.279,0.917,0.214)],signal,0.012,True,True)
    shell([(1.465,1.28,0.919,0.216),(1.501,1.282,0.923,0.217)],red,0.006,True,True)
    shell([(1.948,1.312,0.939,0.212),(2.024,1.311,0.941,0.21)],patina,0.013,True,True)
    interior()
    shell([(2.01,1.295,0.918,0.205),(3.143,1.404,0.978,0.226)],glazing,0.015,True,True)
    shell([(3.108,1.425,0.997,0.21),(3.222,1.438,1.034,0.249),(3.324,1.262,0.91,0.207)],cream,0.029)
    shell([(3.226,1.44,1.039,0.25),(3.25,1.413,1.023,0.239)],patina,0.004)
    shell([(3.31,1.26,0.907,0.206),(3.36,1.196,0.85,0.173)],pale,0.016)
    box((0,0,0.955),(1.86,1.19,0.173),patina,0.051)
    for s in (-1,1):
        # Sloping pillars for the front and rear windows, including wrapped quarter panes.
        for x in (-1.086,-0.365,0.365,1.086):
            a,b=(x,s*0.923,2.),(x*1.077,s*0.985,3.121)
            spar(a,b,0.074,0.096,coal,0.011)
            spar(Vector(a)+s*Y*.039,Vector(b)+s*Y*.039,0.057,0.042,cream,0.009)
        for x in (-1,1):
            a,b=(1.298*x,s*0.71,1.994),(1.413*x,0.77*s,3.114)
            spar(a,b,0.096,0.079,cream,0.009)
            if s==-1:
                spar((1.306*x,0,1.995),(1.419*x,0,3.12),0.07,0.089,cream,0.009)
                box((1.293*x,0,1.75),(.064,1.209,0.33),sea,0.022)
                for j in range(5):
                    box((1.337*x,0,1.641+j*0.053),(.05,1.08,0.02),patina,0.003)
            box((x*.756,s*.923,1.739),(.565,.036,.321),cream,0.011)
            for bx in (-1,1):
                for by in (-1,1):
                    disc((x*.756+bx*.24,s*.949,1.744+by*.121),Y,.017,.02,patina,0,6)
            spar((x*.934,s*.891,1.49),(x*1.001,s*.932,1.956),.023,.018,rust)
            box((x*.86,s*.905,3.317),(.386,.094,.081),patina,0.012)
            box((x*.86,s*.962,3.324),(.232,.026,.034),lamp,0.009)
            rod((x*.81,s*.63,.893),(x*.81,s*.63,1.215),.064,steel,0.007)
            disc((x*.81,s*.63,.884),Z,.139,.078,tire,0.009)
            rod((x*.916,s*.74,3.317),(x*.916,s*.74,3.40),.033,patina)
        box((0,s*.927,1.472),(.69,.046,.932),sea,.02)
        box((0,s*.953,1.485),(.584,.021,.761),cream,.017)
        box((0,s*.968,1.389),(.58,.029,.164),signal,.004)
        for x in (-.341,.341):
            rod((x,s*.963,1.088),(x,s*.985,2.004),.019,patina)
        box((.204,s*1.012,1.735),(.031,.068,.224),steel,.006)
        for y in (0.697,0.872):
            rod((-0.71,s*y,0.825),(0.71,s*y,0.825),.024,steel,0,12)
        for x in (-.65,.65):
            spar((x,.48*s,1.066),(x,s*.891,.81),.066,.054,patina)
        box((0,s*.84,.809),(1.49,.27,.054),patina,.011)
        for j in range(13):
            box((-.617+j*.10,s*.836,.839),(.033,.246,.015),rail)
        # Side access bar and double hinges.
        for z in (1.274,1.79,2.218,2.831):
            disc((-.338,s*(.989+max(0.,z-2.)*.055),z),Z,.026,.106,patina,.003,12)
        cable([(1.27*s,-.51,1.91),(1.44*s,-.51,1.933),(1.47*s,-.52,2.65),(1.38*s,-.51,2.73)],.016,rail)
    letters("07",(-.724,-.949,1.737),.246,patina)
    letters("C A N O P Y",(.74,-.949,1.748),.078,red)
    # Two blade wipers with hinges, parking position.
    for x in (-.713,.73):
        disc((x,-.965,2.033),Y,.051,.041,patina,.004,12)
        rod((x,-.983,2.03),(x-.164,-1.05,2.613),.014,patina,0,8)
        rod((x-.224,-1.034,2.326),(x-.132,-1.081,2.91),.02,tire,0,8)
    box((0,-.993,2.998),(.659,.052,.196),coal,.013)
    letters("RIDGE",(0,-1.025,3.002),.111,lamp)
    # Roof condenser, antenna, wiring and articulated hanger.
    for s in (-1,1):
        box((0,s*.48,3.382),(1.758,.211,.11),sea,.019)
        for j in range(11):
            box((-.774+j*.155,s*.481,3.449),(.085,.221,.034),pale,.006)
        spar((s*.91,0,3.363),(s*.169,0,3.667),.213,.118,patina)
        spar((s*.146,0,3.472),(s*.146,0,3.798),.27,.113,patina)
        for y in (-1,1):
            rod((s*.87,y*.148,3.34),(s*.137,y*.092,3.702),.028,yellow,0,12)
        disc((s*.154,0,3.77),X,.091,.113,steel,.009)
        disc((s*.218,0,3.77),X,.048,.016,patina,.002,6)
    box((0,0,3.691),(.19,.19,.323),patina,.014)
    rod((1.12,0,3.327),(1.12,0,3.474),.042,tire,.007)
    rod((1.12,0,3.458),(1.248,0,3.996),.012,patina,0,10,.005)
    cable([(-.72,-.31,3.342),(-.52,-.33,3.472),(-.17,-.338,3.52),(-.13,-.21,3.77)],.021,coal)
    assembly("Car 07")
    # Running gear sits on the two steel ropes, with a center traction cable.
    box((0,0,3.888),(1.795,.235,.181),patina,.032)
    box((0,0,3.979),(.531,.754,.135),sea,.024)
    for x in (-.739,.739):
        for s in (-1,1):
            spar((x,0,3.942),(x,.366*s,4.314),.122,.119,yellow)
            for j in (-1,1):
                xc=x+j*.164
                disc((xc,s*.277,4.347),Y,.148,.053,steel,0.007)
                for y in (-.035,.035):
                    disc((xc,s*.277+y,4.347),Y,.17,.017,patina,.005)
                disc((xc,s*.365,4.347),Y,.066,.116,rail,.009,12)
                disc((xc,s*.43,4.347),Y,.036,.028,steel,.001,6)
            box((x,.362*s,4.349),(.559,.063,.137),sea,.015)
            box((x,.273*s,4.535),(.72,.148,.034),rail,.008)
        disc((x,0,4.069),X,.102,.246,steel,.011,12)
    assembly("Track clamps")
    save("cable_car")

def deck():
    # Thirteen distinct strips in the 1.8 m plank scan. The GLB exporter
    # flips the V coordinate. Map end grain and bevels in the same strip.
    rng = Random(2703)
    for k in range(19):
        x = (k-9)*.143
        w, length, h = rng.uniform(.132,.139), rng.uniform(1.81,1.837),rng.uniform(.066,.073)
        z = .755 + rng.uniform(-.001,.001)
        board = box((x,.012,z),(w,length,h),cork,.004)
        mesh = board.data
        uv = mesh.uv_layers.active
        row = (k*5+8)%13
        shift = rng.uniform(-.5,.5)
        flip = -1 if k%3==1 else 1
        for face in mesh.polygons:
            for i in face.loop_indices:
                v = mesh.vertices[mesh.loops[i].vertex_index].co
                if abs(face.normal.x)>.5:
                    a, b = v.y, v.z
                elif abs(face.normal.y)>.5:
                    a, b = v.z, v.x*.94
                else:
                    a, b = v.y, v.x*.94
                uv.data[i].uv = (shift+flip*a/1.8, 1-row/13-b/1.8)
        for y in (-.68,.68):
            bx, by = x+rng.uniform(-.007,.007),y+rng.uniform(-.009,.009)
            m = rail if rng.random()>.23 else rust
            top = z+h*.5
            disc((bx,by,top),Z,.022,.003,patina,0,12)
            disc((bx,by,top+.003),Z,.012,.006,m,0,6)
    # Angle iron sits below the car's footboards across their full travel.
    for s in (-1,1):
        box((s*1.356,.02,.738),(.029,1.869,.106),sea,.005)
        box((s*1.335,.02,.79),(.07,1.86,.009),rail,.003)
        for k in range(12):
            y = -.838+k*.156
            disc((s*1.375,y,.735),X,.016,.014,steel,0,6)
            if k%2:
                box((s*1.328,y,.795),(.045,.135,.003),yellow)
        # Service number plate, paint chips and two straps on each fascia.
        box((0,s*.92+.012,.714),(2.735,.047,.152),patina,.004)
        box((0,s*.947+.012,.727),(2.702,.01,.077),yellow,.002)
        for j in range(16):
            box(((j-7.5)*.165,s*.953+.012,.727),(.062,.004,.095),coal,0,(0,.6,0))
        for x in (-1.08,1.08):
            box((x,s*.953+.012,.702),(.126,.019,.178),sea,.005)
            for dz in (-.045,.045):
                disc((x,s*.97+.012,.702+dz),Y,.015,.023,steel,0,6)
        box((.45,s*.967+.012,.717),(.382,.02,.119),pale,.004)
    letters("TC — 07",(.45,-.97,.72),.069,coal)

def station():
    # A timber loading platform on two pairs of deep iron piles.
    for x in (-1.079,1.079):
        for y in (-.68,.68):
            rod((x,y,-1.715),(x,y,.683),.114,patina,.008)
            rod((x,y,-1.501),(x,y,-.064),.226,pale,.011,12)
            disc((x,y,-.046),Z,.207,.099,rust)
            disc((x,y,.552),Z,.187,.128,patina)
            spar((x,y,.045),(x*.462,y,.612),.086,.076,rail)
        box((x,.021,.62),(.16,1.872,.119),patina,.008)
    for y in (-.68,.68):
        box((0,y,.707),(2.713,.12,.11),patina,.008)
    deck()
    # A single offset mast, clear of the car. Wires terminate at insulators on the yoke.
    for y in (-.51,.51):
        spar((-2.05,y,-.59),(-1.775,y,4.636),.19,.173,sea,.012)
        rod((-2.05,y,-1.18),(-2.05,y,.453),.195,patina,.01,8)
        disc((-2.046,y,.467),Z,.23,.079,pale,.009,12)
        disc((-2.046,y,.583),Z,.191,.089,yellow,.009,12)
        for j in range(4):
            z=.94 + j*.84
            spar((-1.987+(z-1.)*.054,y,z),(-1.949+(z-1.)*.054,-y,z+.833),.048,.052,rail)
        spar((-1.847,y,3.644),(-1.508,y,4.395),.075,.075,pale)
        box((-1.704,y,4.61),(.84,.157,.203),sea,.011)
        disc((-1.82,y,4.802),Z,.102,.265,patina,.011)
        disc((-1.82,y,4.97),Z,.082,.078,signal,.006)
    for z in (1.71,2.56,3.407,4.21):
        box((-2.05+.054*(z+.59),0,z),(.146,1.1,.075),rail,.008)
    box((-1.862,0,4.303),(.21,1.289,.463),patina,.019)
    for y,z in ((-.277,4.168),(.277,4.168),(0,4.062)):
        disc((-1.58,y,z),X,.076,.46,steel,.009,16)
        for k in range(4):
            disc((-1.677+k*.085,y,z),X,.108,.039,coal,.004)
    for y in (-.836,.836):
        box((-1.568,y,.719),(.66,.149,.098),patina,.006)
    disc((-1.888,-.661,4.321),Y,.134,.093,rail,.006)
    disc((-1.888,-.715,4.321),Y,.094,.04,lamp,.008)
    cable([(-1.72,.51,4.524),(-1.623,.72,4.1),(-1.843,.837,2.8),(-2.033,.83,1.131),(-2.,.5,.431)],.029,coal)
    assembly("West anchorage")
    save("tram_station")
    for y,z in ((-.277,4.168),(.277,4.168),(0,4.062)):
        cable([(-1.571,y,z),(0,y,z),(1.4,y,z),(13,y,z+.53),(30,y,z+2.246),(40,y,z+3.68),(45.54,y,z+4.64)],.025 if y else .017,patina)
    assembly("Spiral strands",bake=False)
    save("tram_span")

def receiver():
    # Upper terminus. Datum at the running ropes, z=0. Four tapered legs
    # backed into the high bank under the operator's gallery.
    def corner(s,t,k):
        w=2.03-.132*k
        return (s*w,t*w,-13.32+k*1.63)
    for s in (-1,1):
        for t in (-1,1):
            x,y,z=corner(s,t,0)
            box((x,y,-15.105),(.81,.81,4.06),pale,.02)
            disc((x,y,-13.01),Z,.36,.32,rust,0,8)
            spar(corner(s,t,0),corner(s,t,6),.202,.21,sea,0)
            for k in range(6):
                for a,b in ((-s,t),(s,-t)):
                    spar(corner(s,t,k),corner(a,b,k+1),.087,.094,rail,0)
                if s==1:
                    spar(corner(s,t,k),corner(-s,t,k),.124,.119,patina,0)
                if t==1:
                    spar(corner(s,t,k),corner(s,-t,k),.124,.119,patina,0)
        for x in (-1.35,1.35):
            box((x,s*1.3,-3.469),(1.12,.29,.398),rust,.008)
            spar((x,s*1.3,-4.98),(x,s*2.11,-3.48),.154,.15,patina,0)
        box((0,s*1.793,-3.473),(5.522,.204,.281),sea,.012)
    box((0,0,-3.334),(5.52,4.6,.19),patina,.012)
    for s in (-1,1):
        for k in range(7):
            box(((k-3)*.9,2.25*s,-2.744),(.05,.05,1.05),yellow)
        for z in (-2.22,-2.7):
            box((0,s*2.25,z),(5.44,.064,.069),yellow)
            box((2.71,s*1.125,z),(.067,2.286,.064),yellow)
            box((-2.71,s*1.715,z),(.067,1.12,.064),yellow)
        box((-2.71,s*1.177,-2.74),(.053,.053,1.054),yellow)
        # Anchorage sheave and braces.
        spar((1.71,.632*s,-3.321),(.397,.632*s,.34),.21,.181,sea)
        spar((-.71,.632*s,-3.321),(.397,.632*s,.34),.19,.181,sea)
        disc((.29,s*.277,-.375),Y,.41,.129,patina,.02)
        disc((.29,s*.36,-.375),Y,.323,.067,rust,.012)
        disc((.29,s*.52,-.375),Y,.119,.392,steel,.014,12)
        box((.295,s*.631,-.449),(.795,.16,.35),rail,.014)
        box((.295,s*.631,.192),(1.02,.19,.146),yellow,.014)
    box((.66,0,-.21),(.323,1.39,.794),patina,.008)
    for y in (-.277,0,.277):
        disc((.29,y,0 if y else -.106),X,.089,.678,steel,.006,12)
    box((.76,1.48,-2.033),(2.772,1.151,2.35),cream,.033)
    box((.74,1.48,-1.543),(2.795,1.183,.833),optic,.016)
    for x in (-.532,.26,1.15,2.044):
        box((x,1.48,-1.53),(.061,1.226,.95),sea)
    box((.777,1.48,-.837),(3.36,1.755,.189),sea,.026)
    rod((1.978,1.48,-.934),(1.978,1.48,1.321),.063,rail,0,10)
    for z in (.821,1.176):
        rod((1.978,1.09,z),(1.978,1.84,z),.041,rail,0,8)
    disc((1.978,1.48,1.41),Z,.102,.209,hot,.017,12)
    # The maintenance ladder descends to the abutment.
    for y in (-.29,.29):
        box((2.35,y,-8.932),(.072,.063,13.61),rail)
        for k in range(5):
            box((2.,y,-4.8-k*2.),(.79,.075,.089),rail)
    for j in range(43):
        box((2.361,0,-3.43-j*.286),(.036,.584,.042),yellow)
    assembly("North ridge receiver")
    save("tram_receiver")

if __name__=="__main__":
    cabin()
    if '--car-only' not in sys.argv:
        station()
        receiver()
