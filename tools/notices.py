"""Build the release notices from the exact locked Cargo packages, offline.

Run from the project root with Python 3.11+ after a locked native build.
No package cache paths or machine configuration appear in the output.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "projects" / "Stillwater" / "assets"
RES = ROOT / "resources"


def notice(file):
    data = file.read_bytes()
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = data.decode("cp1252")
    return "\n".join(line.rstrip() for line in text.strip().splitlines())


def render(platform):
    metadata = subprocess.check_output(["cargo", "metadata", "--offline", "--locked",
        "--format-version", "1", "--filter-platform", platform], cwd=ROOT)
    packages = [p for p in json.loads(metadata)["packages"] if p["source"]]
    packages.sort(key=lambda p: (p["name"], p["version"]))
    dirs = {p["name"]: Path(p["manifest_path"]).parent for p in packages}
    apache = notice(dirs["wgpu"] / "LICENSE.APACHE")
    library = defaultdict(set)
    lines = ["Dreamlight Engine", "=================", "",
        "Engine code and original sample content are distributed under the MIT license.",
        "The engine license is supplied alongside this file. Other work keeps its own terms.",
        "", "Sample asset credits", "--------------------", "",
        "Photographs, scans, textures, models and HDR sky from Poly Haven (CC0 1.0).",
        "https://polyhaven.com/license",
        "https://creativecommons.org/publicdomain/zero/1.0/", ""]
    assets = json.loads((ASSETS / "sources.json").read_bytes())
    for key, row in sorted(assets.items()):
        assert row["license"] == "CC0-1.0"
        lines += [f"{key}  /  {', '.join(row['artists'])}", f"  {row['url']}"]
    lines += ["", "OpenAI Sound generated the ambience, cable car, water drops, footsteps and",
        "Sedge joint sounds. The isolated steps were cut and mixed for each material.",
        "The game also synthesizes short effects at runtime.", "",
        "Typography and icons", "--------------------", "",
        "Studio Sans is a modified Inter face. The fixed 425 weight is renamed and",
        "the private-use characters are reserved for icons. IBM Plex Mono is unmodified.",
        "https://rsms.me/inter/  https://github.com/IBM/plex",
        "The start screen uses Space Grotesk Bold by the Space Grotesk Project Authors.",
        "https://github.com/floriankarsten/space-grotesk",
        "https://github.com/phosphor-icons/core", ""]
    library[notice(RES / "SpaceGrotesk-OFL.txt")].add("Space Grotesk")
    for filename in ("Inter-OFL.txt", "IBM-Plex-OFL.txt", "Phosphor-LICENSE.txt"):
        library[notice(RES / filename)].add(filename.split("-")[0] if filename!="IBM-Plex-OFL.txt" else "IBM Plex Mono")
    header = (dirs["meshopt"] / "vendor" / "src" / "meshoptimizer.h").read_text(encoding="utf8")
    license_block = header.rsplit("/**", 1)[1].split("*/", 1)[0]
    assert "Arseny Kapoulkine" in license_block
    library[re.sub(r"(?m)^ \* ?", "", license_block).strip()].add("meshoptimizer (C++)")
    library[notice(dirs["zstd-sys"] / "zstd" / "LICENSE")].add("Zstandard (C)")
    lines += ["Dependencies", "------------", "",
        f"Cargo.lock, target {platform}. Includes build and test dependencies.",
        "Each link provides the exact upstream source archive for that version.",
        "The MPL components are unmodified and their source remains available under",
        "the Mozilla Public License at the corresponding URLs listed below.", ""]
    for pkg in packages:
        name, ver = pkg["name"], pkg["version"]
        package = f"{name} {ver}"
        license_id = pkg["license"]
        lines.extend([f"{package}   /   {license_id}", f"  https://crates.io/api/v1/crates/{name}/{ver}/download"])
        folder = Path(pkg["manifest_path"]).parent
        files = [p for p in folder.iterdir() if p.is_file() and p.name.lower().startswith(
            ("license", "licence", "copying", "notice", "copyright", "unlicense"))
            and "gpl" not in p.name.lower()]
        if "Apache-2.0" in license_id:
            library[apache].add(package)
        if license_id == "BSL-1.0":
            library[notice(RES / "Boost-LICENSE.txt")].add(package)
        for p in files:
            text = notice(p)
            if "Apache-2.0" in license_id and "apache" in p.name.lower() and "Version 2.0" in text:
                continue
            if text:
                library[text].add(package)
        if not any(package in owners for owners in library.values()):
            raise SystemExit(f"Missing license text for {package} ({license_id})")
    lines += ["", "License texts", "-------------"]
    for idx, (license_text, names) in enumerate(library.items(), start=1):
        lines += ["", f"[{idx}] " + ", ".join(sorted(names)), "", license_text]
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("-o", "--output", default="dist/THIRD-PARTY.txt", type=Path)
    parser.add_argument("--target", default="x86_64-pc-windows-msvc")
    args = parser.parse_args()
    doc = render(args.target)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(doc, encoding="utf8", newline="\n")
    print(f"{args.output} ({len(doc):,} characters)")
