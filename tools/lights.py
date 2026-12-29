"""Build original, synthetic Type C lamps for the Stillwater sample.

The distributions are design examples. They do not describe production
hardware or represent measured photometry.
"""
from math import cos, exp, radians, sin
from pathlib import Path

OUTPUT = Path(__file__).resolve().parents[1] / "projects/Stillwater/assets/lighting"


def lamp(slug, name, size, watts, vertical, planes, cd, model):
    values = []
    for angle in planes:
        c = radians(angle)
        values.append([model(v, v * cos(c), v * sin(c)) for v in vertical])
    peak = max(map(max, values))
    lines = [
        "IESNA:LM-63-2002",
        "[TEST] VIRTUAL",
        "[TESTLAB] Dreamlight",
        "[ISSUEDATE] 12/29/2026",
        "[MANUFAC] Stillwater",
        f"[LUMCAT] {name}",
        "[OTHER] Original synthetic distribution for a virtual luminaire",
        "TILT=NONE",
        f"1 -1 1 {len(vertical)} {len(planes)} 1 2 {size}",
        f"1 1 {watts}",
    ]
    for row in [vertical, planes, *[[round(x * cd / peak, 4) for x in vs] for vs in values]]:
        for start in range(0, len(row), 12):
            lines.append(" ".join(f"{x:g}" for x in row[start:start + 12]))
    (OUTPUT / f"{slug}.ies").write_text("\n".join(lines) + "\n", encoding="ascii", newline="\n")


def fan(angle, x, y):
    """Narrow cutoff above the driver's sightline, broad on both sides."""
    shoulder = exp(-((abs(x) / 24) ** 3.4 + (abs(y + 1) / 10.1) ** 2.45))
    focus = exp(-((x / 11.2) ** 2 + ((y + 0.5) / 6.1) ** 2))
    spill = exp(-((x / 27) ** 2 + ((y + 7) / 19) ** 2))
    return (0.57 * shoulder + 0.37 * focus + 0.08 * spill) / (1 + exp((y - 9.5) / 0.92))


def hood(angle, x, y):
    """Downward pool with two reflector lobes and a slotted upper vent."""
    paint = 0.61 * exp(-((angle / 57) ** 4))
    baffle = 0.66 * exp(-(((abs(x) - 40) / 18) ** 2 + (y / 24) ** 2))
    vent = 0.024 * exp(-(((angle - 124) / 8) ** 2))
    return (paint + baffle) / (1 + exp((angle - 68) / 2.3)) + vent


def gate(angle, x, y):
    """Asymmetric side-mounted beam aimed out across the walking route."""
    deck = exp(-((abs(x + 6) / 39) ** 4) - ((y + 28) / 18) ** 2)
    away = exp(-((x + 28) / 12) ** 2 - ((y + 20) / 14) ** 2)
    return (deck + 0.28 * away + 0.12 * exp(-(angle / 51) ** 2)) / (1 + exp((angle - 74) / 2.3))


if __name__ == "__main__":
    OUTPUT.mkdir(parents=True, exist_ok=True)
    lamp("sedge_fan", "Sedge driving light", "0.094 0.039 0.005", 4,
         [*range(34), 35, 38, 41, 44, 47, 51, 56, 64, 77, 85, 90], range(0, 361, 5), 51, fan)
    lamp("station_hood", "Station canopy lamp", "0.44 0.32 0.16", 12,
         range(0, 181, 2), range(0, 91, 5), 112, hood)
    lamp("lock_gate", "Gate flood", "0.23 0.17 0.08", 18,
         range(0, 91, 2), range(0, 361, 5), 174, gate)
