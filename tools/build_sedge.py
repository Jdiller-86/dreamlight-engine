"""Build Sedge, an original six-legged field sampler.

    blender --background --factory-startup --python-exit-code 2 --python tools/build_sedge.py

Blender coordinates are metres with +Y forward. Each articulated part
has its own pivot. The exported glTF uses +Y up and -Z forward.
"""
from pathlib import Path
from random import Random
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_props import *
from build_canopy import shell, spar

yellow = paint("Honey enamel", (.94, .42, .034), .20, .38)
sun = paint("Goldenrod", (.782, .25, .023), .28, .47)
bone = paint("Faded ivory", (.755, .695, .537), .32, .47)
clay = paint("Umber soil", (.116, .067, .036), .06, .89)
brass = paint("Brass fittings", (.48, .284, .113), .8, .31)
teal = paint("Petrol", (.036, .131, .126), .48, .38)
chrome = paint("Piston rod", (.61, .646, .608), .94, .19)
tread = paint("Track rubber", (.031, .030, .026), .02, .76)
amber = paint("Amber", (1., .33, .043), 0, .19, 3.2)
lamp = paint("Work lamp", (1., .845, .55), 0, .17, 7.)
turquoise = paint("Detector", (.056, .952, .63), 0, .15, 2.8)
rng = Random(29)


def attach(name, center, parent=None):
    obj = assembly(name, Vector(center))
    if parent is not None:
        obj.parent = parent
        obj.location = Vector(center) - parent.matrix_world.translation
    ctx.view_layer.update()
    return obj


def block(pos, dims, mat, bevel=.01):
    return box(pos, dims, mat, bevel)


def panel(pos, normal, body, size, mat):
    obj = letters(body, pos, size, mat)
    obj.rotation_euler = normal.to_track_quat('Z', 'Y').to_euler()
    return obj


def screw(pos, axis, width=.013, mat=steel):
    disc(pos, axis, width, width*.53, mat, 0, 6)


def service_mark():
    # Follow the rake of the front enclosure. The ink sits just above the
    # enamel so the number stays readable all the way to the camera's near clip.
    normal=(Y + Z*(.008/.121)).normalized()
    vertical=(Z - Y*(.008/.121)).normalized()
    front=Y*.6397+Z*.814
    for side in [-1,1]:
        for up in [-1,1]:
            p=front+X*(side*.168)+vertical*(up*.03)
            disc(p,normal,.006,.004,dark,.0008,12)
            disc(p+normal*.002,normal,.0031,.002,steel,0,6)
    panel(front-X*.083+normal*.00075,normal,"06",.101,dark)
    panel(front+X*.066+vertical*.013+normal*.0009,normal,"S E D G E",.032,coal)
    panel(front+X*.065-vertical*.015+normal*.0009,normal,"STILLWATER   /   SURVEY",.0105,coal)
    # Two short contrasting enamel bands at the shoulder.
    for i, paint in enumerate([bone, teal]):
        y=.617-i*.019
        z=.873+(.634-y)*(.073/.076)
        box((0,y,z+.0012),(.316,.021,.0018),paint,0,(-.765,0,0))


def clump(point,angle,width,depth,height):
    # A knobbly irregular group of aggregates pushed against the sole.
    verts=[]
    faces=[]
    rot=Matrix.Rotation(angle,3,'Z')
    for offset,r in [((0,0,0),1.),((.12,.69,.43),.51),((-.09,-.71,.24),.62)]:
        start=len(verts)
        for layer in range(4):
            z=layer*.62-.97
            size=sqrt(max(0.,1.-z*z))
            for i in range(7):
                a=tau*i/7+layer*.57
                factor=size*rng.uniform(.74,1.19)
                v=Vector((cos(a)*factor,sin(a)*factor,z+rng.uniform(-.13,.13)))*r+Vector(offset)
                verts.append(point+rot@Vector((v.x*width,v.y*depth,v.z*height)))
                if layer:
                    last=start+(layer-1)*7
                    b=last+i
                    c=last+(i+1)%7
                    faces.extend([(b,c,c+7),(c+7,b+7,b)])
        faces.append(tuple(range(start+6,start-1,-1)))
        faces.append(tuple(range(start+21,start+28)))
    mesh=bpy.data.meshes.new("Packed clay")
    mesh.from_pydata(verts,[],faces)
    mesh.update()
    obj=bpy.data.objects.new("Packed clay",mesh)
    ctx.collection.objects.link(obj)
    finish(obj,clay)


def bumper(end, z, mat):
    cable([(x, end*y, z+d) for x,y,d in [
        (-.308,.507,.017), (-.303,.614,.013),(-.251,.718,0),
        (-.162,.734,0),(.162,.734,0),(.251,.718,0),(.303,.614,.013),(.308,.507,.017)
    ]],.021,mat)
    for side in (-1,1):
        spar((side*.206,end*.588,z-.052),(side*.206,end*.727,z),.06,.036,dark)


def body():
    # Keel, two continuous seals, and a chamfered cast shoulder.
    shell([(.514,.189,.421,.077),(.565,.25,.537,.117),(.679,.287,.608,.099)], dark, .018)
    shell([(.593,.268,.586,.086),(.652,.308,.636,.092),(.716,.31,.642,.093)], teal, .012)
    shell([(.71,.335,.648,.1),(.762,.335,.648,.1)], coal, .009)
    shell([(.752,.345,.642,.092),(.873,.335,.634,.122),(.946,.27,.558,.084)], yellow, .016)
    shell([(.944,.247,.538,.108),(.976,.245,.538,.108)], dark, .007)
    panel((0,-.643,.816),-Y,"F I E L D    S E R V I C E",.035,coal)
    service_mark()
    for s in (-1,1):
        bumper(s,.637,steel)
        block((0,s*.643,.705),(.38,.033,.074),coal,.012)
        for i in range(-7,8):
            block((i*.022,s*.66,.704),(.009,.011,.05),dark,.002)
        for v in (-1,1):
            # Bumper lights in rubber surrounds.
            p=Vector((v*.238,s*.609,.8))
            u=(Y*s+X*v*.54).normalized()
            for lift,d,r,m in [(.011,.039,.053,coal),(.03,.016,.045,steel),(.04,.016,.038,lamp if s==1 else hot)]:
                disc(p+u*lift,u,r,d,m,.003,20)
            p=Vector((v*.251,s*.604,.608))
            ring(p,Y*s,.038,.008,orange,16)
            spar(p+Y*s*.003,p-Y*s*.117,.049,.059,dark)
        # Side-mounted replaceable power modules with catches and rails.
        block((s*.326,0,.868),(.081,.795,.178),coal,.019)
        for j in (-1,1):
            y=j*.191
            block((s*.361,y,.874),(.051,.373,.153),bone if j>0 else sun,.015)
            for v in (-1,1):
                block((s*.389,y+.115*v,.877),(.023,.049,.082),dark,.004)
                block((s*.401,y+.115*v,.889),(.012,.033,.051),steel,.002)
            panel((s*.387,y,.872),X*s,"06" if j>0 else "SEDGE",.115 if j>0 else .044,dark)
            for z in (.819,.924):
                for v in (-1,1):
                    screw((s*.388,y+.163*v,z),X*s,.007)
        cable([(s*.264,-.49,.934),(s*.332,-.333,.994),(s*.332,.333,.994),(s*.264,.49,.934)], .014,steel)
        for j in range(-2,3):
            block((s*.311,j*.112,.675),(.028,.086,.018),dark,.004)
        for i in (-1,0,1):
            y=.46*i
            disc((s*.316,y,.697),X*s,.102,.106,dark,.011,24)
            disc((s*.35,y,.697),X*s,.097,.035,steel,.006,24)
            for dz in (-.072,.072):
                screw((s*.368,y,.697+dz),X*s)
        # Embedded status strip and service data connector.
        for j in range(5):
            block((s*.346,.409+j*.026,.832),(.012,.017,.041),turquoise if j<4 else coal,.002)
    for i in (-1,0,1):
        spar((i*.163,-.496,.538),(i*.163,.496,.538),.063,.061,steel,.009)
    # Raised horizontal radiator and heat fins.
    block((0,-.262,.976),(.449,.487,.038),coal,.018)
    for i in range(-2,3):
        block((0,-.087+i*.02,1.),(.39,.011,.016),steel,.003)
    for lift,r,d,m in [(1.,.164,.03,dark),(1.026,.158,.034,steel),(1.043,.143,.014,coal)]:
        disc((0,-.313,lift),Z,r,d,m,.004)
    for i in range(3):
        ring((0,-.313,1.059),Z,.044+.038*i,.005,dark,24)
    for i in (-1,1):
        spar((.093,-.313+i*.1,1.067),(-.093,-.313-i*.1,1.067),.01,.011,steel,.002)
    for i in range(8):
        a=i*tau/8
        box((sin(a)*.074,-.313+cos(a)*.074,1.052),(.037,.098,.005),dark,.002,(0,.13,-a-.31))
    # Rear e-stop and sprung whip.
    disc((.187,-.446,.994),Z,.026,.031,brass,.004,12)
    disc((.187,-.446,1.014),Z,.022,.026,hot,.005,12)
    a=Vector((-.192,-.44,.995))
    rod(a,a+Z*.11,.019,dark,.005,12,.01)
    rod(a+Z*.09,a+Z*.552-Y*.083,.006,dark,0,10,.0024)
    disc(a+Z*.55-Y*.083,Z,.009,.024,orange,.002,10)
    # The mast is offset so one side exposes the bundled lines.
    for z,r,h,m in [(.971,.183,.067,steel),(1.012,.174,.054,coal),(1.042,.151,.038,sun),(1.069,.127,.031,dark)]:
        disc((0,.24,z),Z,r,h,m,.006)
    for i in range(10):
        a=i*tau/10
        screw((.164*cos(a),.24+.164*sin(a),1.009),Z,.011)
    return attach("Chassis", ZERO)


def scanner(root):
    p=Vector((0,.24,1.082))
    disc(p,Z,.13,.043,steel,.008)
    block(p+Z*.085,(.368,.252,.134),teal,.026)
    block(p+Z*.147,(.423,.219,.146),yellow,.035)
    block(p+Z*.136+Y*.105,(.4,.051,.145),coal,.021)
    block(p+Z*.217+Y*.03,(.413,.24,.018),bone,.008)
    for s in (-1,1):
        a=p+Z*.125+X*(s*.087)+Y*.137
        r=.066 if s==1 else .048
        disc(a,Y,r,.034,steel,.004)
        disc(a+Y*.017,Y,r*.88,.019,optic,.004)
        ring(a+Y*.029,Y,r*.69,.004,turquoise if s==1 else dark,24)
        disc(a+Y*.027,Y,r*.54,.009,optic,.004)
        disc(a+Y*.031,Y,r*.34,.005,coal,0)
        disc(a+Y*.035+X*.007+Z*.007,Y,r*.082,.005,bone,.001,12)
        for k in range(6):
            angle=k*tau/6
            bolt=a+Y*.017+(X*cos(angle)+Z*sin(angle))*r*.915
            screw(bolt,Y,r*.048,dark)
        screw(p+Z*.186+X*(s*.162)+Y*.131,Y,.006,steel)
        screw(p+Z*.079+X*(s*.166)+Y*.131,Y,.006,steel)
        disc(p+Z*.135+X*(s*.202),X,.052,.024,dark,.005,20)
        disc(p+Z*.135+X*(s*.217),X,.041,.014,steel,.003,16)
        screw(p+Z*.135+X*(s*.225),X,.019,dark)
        cable([p+Z*.123+X*(s*.118)-Y*.076,p+Z*.11+X*(s*.137)-Y*.177,
               p+Z*.035+X*(s*.094)-Y*.202,p+X*(s*.088)-Y*.07],.012,coal)
    panel(p+Z*.153-Y*.11,-Y,"S E D G E    /    06",.042,teal)
    for z,h,r,m in [(.225,.014,.077,steel),(.246,.036,.066,dark),(.267,.016,.063,amber),(.282,.022,.065,coal)]:
        disc(p+Z*z,Z,r,h,m,.004,20)
    # A slow independent scan, on a loop shared with the leg solver.
    head=attach("Survey head",p,root)
    for frame in range(1,241,6):
        a=(frame-1)*tau/240
        head.rotation_euler.z=.47*sin(a)+.084*sin(3*a)
        head.rotation_euler.x=.059*sin(a*2)-.033
        head.keyframe_insert(data_path="rotation_euler",frame=frame)


def joint(p,axis,depth,radius):
    disc(p,axis,radius,depth,coal,.006,20)
    for s in (-1,1):
        face=p+axis*s*depth*.5
        disc(face,axis,radius*.93,.023,steel,.004,18)
        disc(face+axis*s*.016,axis,radius*.75,.027,dark,.003,16)
        disc(face+axis*s*.03,axis,radius*.51,.018,yellow,.003,12)
        screw(face+axis*s*.041,axis,.016,dark)


def leg(root,s,j):
    tag=("R" if s>0 else "L")+str(2-j)
    hip=Vector((s*.355,j*.46,.697))
    foot=Vector((s*(.852-.151*abs(j)),j*.815,.103))
    outward=(foot-hip)
    outward.z=0
    outward.normalize()
    axis=outward.cross(Z).normalized()
    knee=hip+outward*.456+Z*.173
    # A rigid shell over twin actuator rails. The hose stays on this link.
    d=(knee-hip).normalized()
    u=axis.cross(d).normalized()
    if u.z<0:
        u=-u
    joint(hip,axis,.128,.084)
    rod(hip,knee,.061,dark,.009,12,.047)
    rod(hip+d*.067,knee-d*.077,.083,yellow,.007,8,.066)
    rod(hip+d*.129,hip+d*.172,.082,bone,.002,8,.08)
    rod(hip+d*.186,hip+d*.196,.079,coal,.002,8,.079)
    for sign in (-1,1):
        q=axis*sign*.077-u*.028
        rod(hip+q+d*.069,knee+q-d*.094,.018,steel,.003,12)
        rod(hip+q+d*.109,hip+q+d*.216,.023,dark,.003,12)
    cable([hip+u*.062,hip+u*.13+d*.111,knee+u*.095-d*.097,knee+u*.035],.014,coal)
    for k in (.251,.297,.343):
        rod(hip+d*k+u*.071,hip+d*(k+.011)+u*.071,.023,steel,0,10)
    upper=attach("Hip."+tag,hip,root)
    # Exposed piston, forked shin and a protected cable run.
    d=(foot-knee).normalized()
    joint(knee,axis,.139,.092)
    rod(knee+d*.047,knee+d*.383,.08,yellow,.009,8,.051)
    rod(knee+d*.206,knee+d*.32,.071,teal,.006,8,.061)
    for k in range(4):
        rod(knee+d*(.313+k*.02),knee+d*(.323+k*.02),.062-k*.002,coal,.002,12)
    rod(knee+d*.381,foot-d*.163,.031,chrome,.002,16)
    rod(foot-d*.219,foot-d*.041,.047,dark,.005,12,.034)
    rod(foot-d*.224,foot-d*.187,.052,sun,.003,12)
    for sign in (-1,1):
        s2=axis*sign
        rod(knee+d*.109+s2*.058,foot-d*.123+s2*.039,.013,steel,.002,10)
        rod(knee+d*.09+s2*.058,knee+d*.157+s2*.057,.022,dark,.003,10)
    cable([knee-d*.035-outward*.051,knee+d*.182-outward*.109,
           knee+d*.41-outward*.093,foot-d*.14-outward*.072,foot-d*.065],.011,coal)
    for k in range(3):
        a=foot-d*(.041+.019*k)
        disc(a,d,.046+k*.001,.014,tread,.004,12)
    shin=attach("Knee."+tag,knee,upper)
    joint(foot,axis,.1,.054)
    disc(foot-Z*.033,Z,.071,.038,dark,.009,12)
    disc(foot-Z*.059,Z,.106,.032,sun,.007,12)
    disc(foot-Z*.075,Z,.115,.025,tread,.004,12)
    for i in range(6):
        a=i*pi/3
        normal=X*cos(a)+Y*sin(a)
        box(foot+normal*.083-Z*.09,(.079,.061,.026),tread,.006,(0,0,a))
        screw(foot+normal*.089-Z*.043,Z,.009)
        tangent=Z.cross(normal)
        for k in range(rng.randint(2,5)):
            u=rng.uniform(-.034,.034)
            he=rng.uniform(.004,.014)
            p=foot+normal*rng.uniform(.111,.116)+tangent*u-Z*rng.uniform(.073,.099-he)
            clump(p,a,rng.uniform(.006,.012),rng.uniform(.004,.018),he)
    disc(foot-Z*.089,Z,.066,.024,tread,.005,12)
    attach("Pad."+tag,foot,shin)


if __name__=="__main__":
    ctx.scene.frame_end=241
    root=body()
    scanner(root)
    for side in (-1,1):
        for row in (1,0,-1):
            leg(root,side,row)
    save("sedge", animated=True)
