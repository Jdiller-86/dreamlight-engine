"""Field induction loop and removable status rail for the Sedge demo.

    blender --background --factory-startup --python-exit-code 2 --python tools/build_plates.py
"""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_props import *


def plate():
    # Recess the rim into the ground and let the central contact take
    # the load. The player can drive across the loop from either side.
    for r, level, height, mat in [
        (.465, -.067, .184, coal), (.436, .018, .047, dark),
        (.304, .038, .025, steel), (.289, .047, .021, copper),
        (.272, .052, .022, dark), (.252, .058, .019, coal),
        (.231, .067, .026, ochre), (.204, .077, .016, dark),
        (.142, .086, .008, steel), (.113, .083, .028, coal),
        (.087, .096, .012, optic)]:
        disc(Z*level, Z, r, height, mat, .005 if height > .011 else .002, 48)
    for r, level, thick, mat in [(.44,.03,.009,steel),(.35,.043,.012,coal),
                                  (.31,.045,.009,dark),(.185,.082,.004,copper),
                                  (.164,.082,.004,copper),(.074,.1,.004,copper)]:
        ring(Z*level, Z, r, thick, mat, 64)
    for i in range(12):
        a = i*pi/6 + pi/12
        n = X*cos(a) + Y*sin(a)
        box(n*.404 + Z*.039, (.047,.082,.016), ochre if i%3 == 0 else steel, .003, (0,0,a))
        disc(n*.403 + Z*.05, Z, .014, .012, dark, .002, 6)
        disc(n*.405 + Z*.056, Z, .005, .002, coal, 0., 6)
        box(n*.219 + Z*.081, (.026,.006,.003), coal, 0., (0,0,a))
        if i%3==1:
            box(n*.35 + Z*.051,(.11,.016,.019), dark, .004, (0,0,a))
        if i%3==0:
            block=n*.458+Z*.017
            box(block,(.083,.106,.052),dark,.008,(0,0,a))
            box(block+Z*.026,(.074,.064,.017),orange,.004,(0,0,a))
    for a in [-pi/2, 0, pi/2, pi]:
        label = letters("S  /  6", (cos(a)*.36,sin(a)*.36,.049), .024, ivory)
        label.rotation_euler = (0,0,a+pi/2)
    assembly("Induction loop")
    save("induction")


def rail():
    # The same rail can display different states via the instance material.
    for j in range(4):
        start = j*pi/2
        points = [(cos(a)*.35, sin(a)*.35, .054)
                  for i in range(20) for a in [start+.054+(pi/2-.108)*i/19]]
        cable(points, .008, ivory)
    ring(Z*.102, Z, .052, .0065, ivory, 36)
    disc(Z*.102, Z, .029, .008, ivory, .002, 16)
    assembly("Induction lights")
    save("induction_lights")


if __name__ == "__main__":
    plate()
    rail()
