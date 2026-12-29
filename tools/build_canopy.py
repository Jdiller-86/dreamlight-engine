"""Build the Canopy cable tram, station and wire span in metres.
Run with blender --background --factory-startup --python tools/build_canopy.py.
Local X is the track, -Y faces the forest trail, Z up.
"""
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_props import *

# Powder-coated, sun-faded sheet steel, a zinc roof and tinted glass in rubber gaskets.
cream = paint("Bone enamel", (0.65,0.588,0.425),0.22,0.51)
pale = paint("Lacquered zinc", (0.465,0.493,0.443),0.65,0.46)
patina = paint("Waxed iron", (0.133,0.127,0.101),0.6,0.57)
rail = paint("Handrail", (0.20,0.186,0.15),0.54,0.57)
sea = paint("Storm blue", (0.074,0.16,0.16),0.35,0.49)
glazing = paint("Insulated glass", (0.014,0.052,0.059),0.72,0.136)
rust = paint("Oxide", (0.312,0.093,0.035),0.45,0.65)
signal = paint("Vermilion", (0.73,0.111,0.022),0.22,0.42)
yellow = paint("Primer", (0.72,0.32,0.046),0.23,0.435)
lamp = paint("Tungsten", (1,0.57,0.19),0,0.26,3.2)
cork = paint("Timber", (0.26,0.135,0.059),0,0.88)
tire = paint("Rubber", (0.021,0.021,0.018),0.025,0.93)
red = paint("Deep oxide", (0.197,0.028,0.012),0.37,0.61)

def shell(levels,mat,bevel=0):
    v=[]
    for z,w,d,r in levels:
        v.extend([(w-r,-d,z),(w,-d+r,z),(w,d-r,z),(w-r,d,z),(-w+r,d,z),(-w,d-r,z),(-w,-d+r,z),(-w+r,-d,z)])
    f=[tuple(range(7,-1,-1)),tuple(range(len(v)-8,len(v)))]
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

def cabin():
    shell([(1.06,1.08,0.73,0.185),(1.29,1.25,0.895,0.225),(1.97,1.306,0.925,0.212)],cream,0.026)
    shell([(0.99,1.074,0.729,0.185),(1.13,1.151,0.79,0.208)],sea,0.018)
    shell([(1.25,1.247,0.899,0.216),(1.42,1.279,0.917,0.214)],signal,0.012)
    shell([(1.465,1.28,0.919,0.216),(1.501,1.282,0.923,0.217)],red,0.006)
    shell([(1.948,1.312,0.939,0.212),(2.024,1.311,0.941,0.21)],patina,0.013)
    shell([(2.01,1.295,0.918,0.205),(3.143,1.404,0.978,0.226)],glazing,0.028)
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
    for k in range(10):
        box((-1.232+.273*k,.03,.764),(.259,1.79,.07),cork,.005)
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
        cable([(-1.571,y,z),(0,y,z),(1.4,y,z),(13,y,z+.53),(37,y,z+3.25),(67,y,z+8.4)],.025 if y else .017,patina)
    assembly("Spiral strands",bake=False)
    save("tram_span")

if __name__=="__main__":
    cabin()
    station()
