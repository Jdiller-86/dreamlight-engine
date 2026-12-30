"""Build and exercise the Studio and player archives. This never publishes a release.

Run from a clean clone with Python 3.11+, Git, MSVC and stable Rust. Verification
requires a hardware graphics device and a desktop session. No cloud services or
third-party Python packages are used. All staging is private to this invocation.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import zipfile

import notices
from verify_content import ROOT, links, verify

TARGET = "x86_64-pc-windows-msvc"
OUTPUT = ROOT / "dist"
CACHE = ROOT / ".cache" / "release-target"
PROJECT = Path("projects/Stillwater")
ENTRY = PROJECT / "Canopy.dream"
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
STUDIO = f"Dreamlight-Studio-{VERSION}-windows-x64"
DEMO = f"Canopy-{VERSION}-windows-x64"
BC7 = f"Canopy-{VERSION}-BC7-windows-x64"
REPO = "https://github.com/Jdiller-86/dreamlight-engine"


def command(*args, cwd=ROOT, env=None, timeout=240):
    print("  ", Path(args[0]).name, *args[1:], flush=True)
    subprocess.run(args, cwd=cwd, env=env, timeout=timeout, check=True,
                   creationflags=subprocess.CREATE_NO_WINDOW)


def build():
    flags = ["-Ctarget-feature=+crt-static",
             f"--remap-path-prefix={Path.home()}=/build/user",
             f"--remap-path-prefix={ROOT}=/src/dreamlight"]
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags),
               CARGO_TARGET_DIR=str(CACHE), CFLAGS="/Brepro")
    command("cargo", "build", "--release", "--locked", "--bins", "--target", TARGET,
            env=env, timeout=3600)
    return CACHE / TARGET / "release"


def check_exe(path):
    data = path.read_bytes().lower()
    if not data.startswith(b"mz"):
        raise ValueError(f"Invalid executable {path.name}")
    for key in (str(Path.home()), str(ROOT), "vcruntime140.dll", "msvcp140.dll"):
        for form in (key, key.replace("\\", "/")):
            if any(form.lower().encode(enc) in data for enc in ("utf8", "utf-16-le")):
                raise ValueError(f"Unexpected host path or CRT dependency in {path.name}")


def text(path, data):
    path.write_text(data, encoding="utf8", newline="\n")


def stage(work, bins):
    studio = work / STUDIO
    studio.mkdir()
    cli = studio / "dreamlight-cli.exe"
    editor = studio / "Dreamlight.exe"
    for source, target in (("dreamlight-studio.exe", editor), ("dreamlight.exe", cli)):
        shutil.copyfile(bins / source, target)
        check_exe(target)
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--", PROJECT.as_posix()], cwd=ROOT)
    for name in tracked.decode("utf8").strip("\0").split("\0"):
        relative = Path(name)
        if any(part.startswith(".") for part in relative.parts) or (ROOT / relative).is_symlink():
            raise ValueError(f"Unexpected project entry {name}")
        (studio / relative).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / relative, studio / relative)
    verify(studio)
    shutil.copyfile(ROOT / "LICENSE", studio / "Engine-LICENSE.txt")
    text(studio / "THIRD-PARTY.txt", notices.render(TARGET))
    text(studio / "START HERE.txt", f"""Dreamlight Studio {VERSION}   /   Windows x64

Extract the full archive into a writable folder. Open Dreamlight.exe.
Press F1 for the control list, F5 to play and Esc to return to Studio.
Use File > Save as in an empty folder to start from a copy.
Press B to inspect procedural layers and F8 to record a walk.
Select Player & camera and choose Start screen > Preview to try all three routes.
Open projects/Stillwater/Sedge.dream to inspect the walking rig in Motion.

For a lighter quality preset, open PowerShell in this folder and run
    .\\Dreamlight.exe --quality Balanced

The command-line tools are in dreamlight-cli.exe. Run with --help for options.
The editor and player work offline. FFmpeg is optional for MP4 encoding.
Read the included Guide.md for the walkthrough and illustrated examples.
""")
    for figure in ("surface.png", "motion.png", "start.png", "footing.png", "lamps.png",
                   "night.png", "pebbles.png", "profiler.png"):
        shutil.copyfile(ROOT / "docs" / figure, studio / figure)
    guide = (ROOT / "docs/guide.md").read_text(encoding="utf8")
    guide = guide.replace("](../projects/", "](projects/")
    text(studio / "Guide.md", guide.replace("](../", f"]({REPO}/blob/main/"))
    # Launch outside the bundle to catch accidental dependencies on the working directory.
    command(cli, "check", cwd=work)
    command(cli, "check", PROJECT / "Stillwater.dream", cwd=work)
    demo = work / DEMO
    command(cli, "export", studio / ENTRY, "-o", demo, cwd=work)
    for ext in ("exe", "dlpak"):
        (demo / f"Game.{ext}").rename(demo / f"Canopy.{ext}")
    if not (demo / "THIRD-PARTY.txt").is_file() or digest(demo / "Canopy.exe") != digest(editor):
        raise ValueError("Export did not copy the windowed player and notices")
    text(demo / "START HERE.txt", f"""Canopy   /   Dreamlight Engine {VERSION}

Extract the entire folder and start Canopy.exe.
Keep Canopy.dlpak alongside it. Allow space for temporary game files.

Select a route with the arrow keys and Enter or click its title.
Press Esc to pause, restart, change settings or return to the start screen.
Press F11 for fullscreen or F2 for frame timing.

01   Walk the ridge
Follow the trail uphill. Aim at each blue relay lens and press E.
An arrow points toward a missed relay when it is outside your view.
Connecting all three starts the cable car. Enter skips the departure shot.

02   Pilot Sedge
Meet the six-legged rig. Wait for it to stop, look at the chassis and press E.
Use WASD to drive through each amber loop. The mouse orbits the rig.
Hold Shift to accelerate. Press R to return to the original link point.

03   Night shift
Follow the trail lights on the same Sedge survey at dusk.

WASD   Move        Mouse   Look        Shift   Sprint      Space   Jump
E      Connect     R       Reset       Esc     Menu

After the final objective, select the next route, play again or return to
the start screen. Night shift is the last route.

For a lighter quality preset, open PowerShell in this folder and run
    .\\Canopy.exe --quality Balanced

Source and editable projects   {REPO}
""")
    return studio, demo


def stage_bc7(work):
    # Cook from the staged sources only, after archiving Studio. No
    # development caches or untracked project files can enter the release.
    cooked = work / BC7
    cooked.mkdir()
    for name in ("Canopy.exe", "THIRD-PARTY.txt", "Engine-LICENSE.txt"):
        shutil.copyfile(work / DEMO / name, cooked / name)
    start = (work / DEMO / "START HERE.txt").read_text(encoding="utf8")
    text(cooked / "START HERE.txt", start + """
This edition includes BC7 textures for High quality on compatible GPUs.
The images take less graphics memory. The package is larger because it
also includes the originals for other settings and graphics devices.
""")
    command(work / STUDIO / "dreamlight-cli.exe", "cook", work / STUDIO / ENTRY,
            "--quality", "High", "-o", cooked / "Canopy.dlpak", cwd=work, timeout=3600)
    return cooked


def digest(path):
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


def bundle(folder):
    path = folder.parent / (folder.name + ".zip")
    with zipfile.ZipFile(path, "x", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
        for file in sorted(folder.rglob("*")):
            if file.is_file():
                archive.write(file, file.relative_to(folder.parent).as_posix())
    return path


def exercise(folder):
    with tempfile.TemporaryDirectory(prefix="Dreamlight unpack ") as scratch:
        unpack = Path(scratch)
        variants = [DEMO]
        if (folder / f"{BC7}.zip").is_file():
            variants.append(BC7)
        for stem in [STUDIO, *variants]:
            with zipfile.ZipFile(folder / f"{stem}.zip") as archive:
                for item in archive.namelist():
                    if not item.startswith(stem + "/") or ".." in Path(item).parts or "\\" in item:
                        raise ValueError(f"Invalid archive entry {item}")
                archive.extractall(unpack)
        studio = unpack / STUDIO
        cli = studio / "dreamlight-cli.exe"
        verify(studio)
        command(cli, "check", cwd=unpack)
        command(studio / "Dreamlight.exe", "--smoke-frames", "32", cwd=unpack)
        views = {"gameplay": ["--play"], "ridge": ["--menu", "0"], "rig": ["--menu", "1"],
                 "night": ["--menu", "2"]}

        def snapshot(scene, stem, view):
            path = unpack / f"{stem}-{view}.png"
            command(cli, "snapshot", scene, *views[view], "--frames", "24", "--width", "1280",
                    "--height", "720", "-o", path, cwd=unpack)
            return digest(path)

        frames = {view: snapshot(studio / ENTRY, "source", view) for view in views}
        if len(set(frames.values())) != len(frames):
            raise ValueError("The start screen did not render distinct views")
        for edition in variants:
            demo = unpack / edition
            game = demo / "Canopy.dlpak"
            command(cli, "check", game, cwd=unpack)
            command(demo / "Canopy.exe", "--smoke-frames", "60", cwd=unpack)
            if edition == DEMO:
                for view in views:
                    if snapshot(game, "packed", view) != frames[view]:
                        raise ValueError(f"Packed {view} frame differs from the editable project")
                print("Editable and packed gameplay and all title frames match")
            else:
                for name, extra in (("original", ["--originals"]), ("optimized", [])):
                    command(cli, "render", game, "--width", "1280", "--height", "720", *extra,
                            "--textures", unpack / f"{name}.json", "-o", unpack / f"{name}.png", cwd=unpack)
                source = json.loads((unpack / "original.json").read_bytes())
                cooked = json.loads((unpack / "optimized.json").read_bytes())
                if (len(cooked) != len(source) or any(t["compressed"] for t in source) or
                        sum(t["bytes"] for t in cooked) >= sum(t["bytes"] for t in source)):
                    raise ValueError("Compressed material test requires a BC7-capable GPU and a cooked package")
                print(f'Loaded {sum(t["compressed"] for t in cooked)} BC7 arrays from the packaged game')
            for scene, ticks, checks, lighting in (
                ("Canopy", 1384, 12, ""),
                ("Sedge", 1282, 9, ""),
                ("Sedge", 1282, 9, "assets/lighting/BlueHour.dlenv"),
            ):
                label = "Night" if lighting else scene
                report = unpack / f"{edition}-{label}.json"
                flags = ["--lighting", lighting] if lighting else []
                command(cli, "replay", studio / PROJECT / f"{scene}.dlplay", game,
                        *flags, "-o", report, cwd=unpack, timeout=900)
                route = json.loads(report.read_bytes())
                if not (route["packed"] and route["scene"] == scene and route["won"] and
                        route["score"] == 3 and route["grounded"] and route["ticks"] == ticks and
                        route["checks_passed"] == checks and route["lighting_setup"] == lighting):
                    raise ValueError(f"Packed game failed the recorded {label} route")
                print(f"Completed {ticks} {label} frames and all {checks} checks for {edition}")
                print(f'{label} {route["quality"]} {route["resolution"]} on {route["device"]} '
                      f'after {route["warmup"]} warmup frames, wall ms {route["wall_ms"]}', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-only", type=Path, help="Exercise existing archives in this directory")
    parser.add_argument("--include-bc7", action="store_true", help="Also build the BC7 edition of Canopy")
    args = parser.parse_args()
    if os.name != "nt":
        raise SystemExit("This packager targets Windows x64")
    if args.verify_only:
        exercise(args.verify_only.resolve())
        return
    verify()
    links()
    bins = build()
    OUTPUT.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".package-", dir=OUTPUT) as work:
        stage_dir = Path(work)
        paths = [bundle(folder) for folder in stage(stage_dir, bins)]
        if args.include_bc7:
            paths.append(bundle(stage_bc7(stage_dir)))
        exercise(stage_dir)
        checksums = stage_dir / "SHA256SUMS.txt"
        text(checksums, "".join(f"{digest(p)}  {p.name}\n" for p in paths))
        for p in paths + [checksums]:
            p.replace(OUTPUT / p.name)
            print(OUTPUT / p.name)


if __name__ == "__main__":
    main()
