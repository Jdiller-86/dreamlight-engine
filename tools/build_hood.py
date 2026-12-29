"""Original canopy service light. Dimensions are metres. The player scene
supplies the small luminous insert and the aiming transform separately.

    blender --background --factory-startup --python-exit-code 2 --python tools/build_hood.py
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_props import *


verdigris = paint("Forest enamel", (.023, .158, .12), .37, .315)
paper = paint("Frosted glass", (.432, .395, .285), .08, .21)
brass = paint("Brass", (.59, .34, .115), .81, .354)


def post():
    # Driven foot and a heavy casing enclosing an external wet-cell pack.
    rod(-Z*.41, Z*.328, .052, dark, .005, 12)
    for h, r, width, material in [
        (.119, .057, .195, steel), (.245, .071, .087, verdigris),
        (.292, .072, .021, ochre), (.31, .061, .02, coal),
        (.455, .049, .29, verdigris), (.605, .054, .029, brass),
        (.678, .046, .13, dark), (.756, .051, .031, steel),
        (1.14, .036, .79, verdigris), (.828,.039,.062, ivory),
        (.878, .04, .014, ochre), (1.43,.039,.063,ochre),
        (1.48,.039,.038,ivory), (1.54,.047,.056, dark),
        (1.656, .038, .174, steel), (1.754,.06,.081,verdigris)]:
        disc(Z*h, Z, r, width, material, .002, 20)
    for h in [.25,.598,.68,.749,1.511,1.555,1.72]:
        disc(Z*h+FRONT*.058, FRONT, .011, .026, dark, .0015, 6)
        disc(Z*h+FRONT*.072, FRONT, .006, .004, brass, .001, 6)
    box(-X*.106+Z*.465,(.177,.161,.35),verdigris,.022)
    for h in [.317,.6]:
        box(-X*.106+Z*h,(.185,.165,.03),dark,.008)
        box(-X*.071+Z*h,(.272,.114,.022),steel,.004)
    box(-X*.109+Z*.46+FRONT*.082,(.15,.019,.212),dark,.006)
    box(-X*.109+Z*.48+FRONT*.093,(.117,.007,.14),ivory,.003)
    letters("07",(-.109,-.097,.493),.067,coal)
    letters("24 V",(-.109,-.098,.442),.021,coal)
    for x in [-.16,-.058]:
        for h in [.54,.421]:
            disc((x,-.098,h),FRONT,.005,.005,brass,.0005,6)
    disc(-X*.115+Z*.641,Z,.019,.048,dark,.005,6)
    cable([(-.115,0,.64),(-.127,0,.725),(-.072,0,.758),(-.03,0,.698)],.0085,coal)
    ring(Z*1.812, Y, .041, .007, steel, 24)
    # A tubular swan neck, two diagonal braces, and retaining pins.
    cable([(0,0,1.66),(.034,0,1.745),(.116,0,1.751),(.272,0,1.751),
           (.342,0,1.732),(.356,0,1.671)],.023,verdigris)
    for side in (-1,1):
        rod((0,.036*side,1.54),(.19,.016*side,1.75),.009,steel,.001,12)
        disc((.19,.024*side,1.754),Y,.015,.016,brass,.001,6)
    for x in [.252,.291]:
        disc(X*x+Z*1.752,X,.028,.019,steel,.002,20)


def lantern():
    center = X*.356
    for z,r,d,mat in [
            (1.65,.043,.08,dark),(1.626,.058,.044,brass),(1.58,.082,.061,verdigris),
            (1.548,.096,.018,coal),(1.504,.19,.022,verdigris),
            (1.493,.185,.012,brass),(1.482,.164,.012,ivory),
            (1.47,.119,.025,steel),(1.453,.108,.019,paper)]:
        disc(center+Z*z,Z,r,d,mat,.0028,40)
    rod(center+Z*1.51,center+Z*1.578,.188,verdigris,.003,48,.078)
    for h,r in [(1.506,.189),(1.57,.09),(1.629,.059)]:
        ring(center+Z*h,Z,r,.0035,steel,48)
    for h in [1.595,1.61]:
        disc(center+Z*h,Z,.092,.009,dark,.002,40)
    for i in range(8):
        a=i*pi/4
        d=X*cos(a)+Y*sin(a)
        disc(center+d*.173+Z*1.524,Z,.0075,.012,brass,.001,6)
        # The cage stops short of the optical centre.
        rod(center+d*.134+Z*1.478,center+d*.116+Z*1.379,.0031,steel,0.,8)
    ring(center+Z*1.379,Z,.116,.0046,dark,32)


if __name__ == "__main__":
    post()
    lantern()
    assembly("Trail lamp")
    save("trail_lamp")
