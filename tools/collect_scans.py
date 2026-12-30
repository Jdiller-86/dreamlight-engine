"""Optional rebuild of the local sample's CC0 scan library. Powered by Poly Haven.

The editor and exported games do not need Python, accounts, or network access.
Run from the repo root with Python 3.11+.
"""
import concurrent.futures
import hashlib
import json
from pathlib import Path
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".cache"
ASSETS = ROOT / "projects" / "Stillwater" / "assets"
CACHE.mkdir(exist_ok=True)
AGENT = "DreamlightEngine/0.1 (CC0 sample scene builder)"
API = "https://api.polyhaven.com/"


def fetch(url, target, info=None):
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists() and (not info or target.stat().st_size == info["size"]):
        return target
    for i in range(4):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": AGENT})
            with urllib.request.urlopen(req, timeout=45) as r:
                data = r.read()
            if info and (len(data) != info["size"] or
                         hashlib.md5(data, usedforsecurity=False).hexdigest() != info["md5"]):
                raise OSError("Asset transfer incomplete")
            target.write_bytes(data)
            return target
        except OSError:
            if i == 3:
                raise
            time.sleep(i + 1)


def metadata(key):
    return json.loads(fetch(API + "files/" + key, CACHE / f"{key}.json").read_bytes())


def asset_record(spec):
    key, kind, res = spec
    meta = metadata(key)
    paths = {}

    def add(name, entry):
        path = Path(name)
        if path.is_absolute() or ".." in path.parts or not entry["url"].startswith("https://"):
            raise ValueError(name)
        dest = ASSETS / path
        fetch(entry["url"], dest, entry)
        paths[path.as_posix()] = {"source": entry["url"], "size": entry["size"],
                                "sha256": hashlib.sha256(dest.read_bytes()).hexdigest()}

    if kind == "mesh":
        spec = meta["gltf"][res]["gltf"]
        add(f"models/{key}/{key}.gltf", spec)
        for name, entry in spec["include"].items():
            add(f"models/{key}/{name}", entry)
        alpha = next((k for k in ["Alpha", "opacity", "twigs_alpha", "twig_alpha", "leaves_alpha"] if k in meta), None)
        if alpha:
            add(f"models/{key}/alpha.png", meta[alpha][res]["png"])
        if "translucency" in meta:
            add(f"models/{key}/translucency.jpg", meta["translucency"][res]["jpg"])
    elif kind == "sky":
        add(f"sky/{key}.hdr", meta["hdri"][res]["hdr"])
    else:
        maps = {"diff": "Diffuse", "normal": "nor_gl", "arm": "arm"}
        if kind == "twig":
            maps = {"diff": "twig_diff", "normal": "twig_nor_gl",
                    "arm": "twig_arm", "alpha": "twig_alpha"}
        if kind == "relief":
            maps["height"] = "Displacement"
        for dest, source in maps.items():
            ext = "png" if dest == "alpha" else "jpg"
            add(f"materials/{key}/{dest}.{ext}", meta[source][res][ext])
    print(key, len(paths), "files", flush=True)
    return key, dict(url="https://polyhaven.com/a/" + key, license="CC0-1.0",
                     artists=list(index[key]["authors"]), files=paths)


materials = [("forest_leaves_02", "2k"),
             ("mud_forest", "2k"), ("river_small_rocks", "2k"),
             ("mossy_rock", "2k"), ("knotted_pine_bark", "1k")]
meshes = [("rock_moss_set_01", "2k"), ("rock_face_02", "2k"),
          ("fern_02", "2k"), ("tree_stump_01", "2k"),
          ("dead_tree_trunk_02", "1k"), ("rock_09", "1k"),
          ("pine_roots", "1k"), ("periwinkle_plant", "1k")]
specs = [(name, "material", r) for name, r in materials] + [
    (name, "mesh", r) for name, r in meshes] + [
    ("fir_tree_01", "twig", "1k"), ("rocky_ridge_puresky", "sky", "2k")]
specs += [(key, "relief", "2k") for key in ("forest_ground_04", "forest_leaves_04", "brown_mud_leaves_01",
                                      "forest_ground_06", "rocky_trail_02")]
specs += [(key, "relief", "2k") for key in ("metasequoia_bark", "chinese_cedar_bark", "pine_bark", "tree_bark_03")]
specs += [(key, "mesh", "1k") for key in ("shrub_02", "shrub_03", "shrub_04", "shrub_sorrel_01",
          "nettle_plant", "grass_medium_01", "dry_branches_medium_01", "moss_01", "root_cluster_02", "fir_sapling", "celandine_01", "rock_moss_set_02")]
specs += [(key, "relief", "2k") for key in ("brown_mud_dry", "red_dirt_mud_01", "weathered_brown_planks")]

if __name__ == "__main__":
    index = json.loads(fetch(API + "assets", CACHE / "assets.json").read_bytes())
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        assets = dict(pool.map(asset_record, specs))
    inventory = ASSETS / "sources.json"
    if inventory.exists():
        # Locally cooked variants keep distinct attribution and input hashes.
        previous = json.loads(inventory.read_bytes())
        for key, record in previous.items():
            if record.get("derivation"):
                assets.setdefault(key, record)
    inventory.write_text(json.dumps(assets, indent=2) + "\n", encoding="utf-8", newline="\n")
