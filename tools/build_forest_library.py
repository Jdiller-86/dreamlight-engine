"""Build render-ready tree variants from the CC0 source meshes.

Build dreamlight in release mode, then run after collect_scans.py with numpy and meshoptimizer. Only the compact outputs ship.
The photogrammetry and foliage inputs are by Poly Haven contributors. This script avoids
the cost of rendering their millions of individual needles at a distance.
"""
import copy
import os
import subprocess
import hashlib
import json
from pathlib import Path
import numpy as np
import meshoptimizer as mo
from broadleaf import broadleaf
from collect_scans import ASSETS, API, CACHE, fetch, metadata


def unit(a):
    return a / np.maximum(np.linalg.norm(a, axis=-1, keepdims=True), 1e-7)


def sprays(vertices, uvs, triangles):
    # Poly Haven's detailed twig assets split stems and individual needles into disconnected islands.
    ends = np.maximum.accumulate(triangles.max(1))
    starts = np.minimum.accumulate(triangles.min(1)[::-1])[::-1]
    stops = np.r_[ends[:-1][ends[:-1] < starts[1:]] + 1, len(vertices)]
    begins = np.r_[0, stops[:-1]]
    ranges = [(i, j) for i, j in zip(begins, stops) if j - i > 10]
    anchors, tips = [], []
    for i, j in ranges:
        v = vertices[i:j]
        t = uvs[i:j, 1]
        anchors.append(v[t > t.max() - 0.045].mean(0))
        tips.append(v[t < t.min() + 0.045].mean(0))
    anchor, tip = np.array(anchors), np.array(tips)
    count = len(anchor)
    rng = np.random.default_rng(1367)
    fwd = unit(tip - anchor)
    scale = np.linalg.norm(tip - anchor, axis=1, keepdims=True)
    side = unit(np.cross(fwd, [0, 1, 0]))
    lift = np.cross(fwd, side)
    twist = rng.uniform(-1.25, 1.25, (count, 1))
    side = side*np.cos(twist) + lift*np.sin(twist)
    # Use two softly folded surfaces with different roll. UVs enclose full shoots on the atlas.
    atlas = np.array([[[0.300, 0.78], [0.644, 0.78], [0.644, 0.395], [0.300, 0.395]],
                      [[0.630, 0.84], [0.985, 0.84], [0.985, 0.414], [0.630, 0.414]],
                      [[0.640, 0.38], [0.994, 0.38], [0.994, 0.032], [0.640, 0.032]]])
    coords, maps, normals, faces = [], [], [], []
    for k, perpendicular in enumerate([side, np.cross(fwd, side)]):
        span = perpendicular * (0.44*scale+0.035)
        end = tip + fwd*(0.12*scale+0.035)
        middle = anchor*0.44+end*0.56+np.cross(perpendicular, fwd)*scale*0.08
        start = anchor-fwd*0.018
        corners = np.stack([start-span, start+span, middle+span, middle-span, end-span, end+span], 1)
        n = unit(np.cross(fwd, perpendicular))
        n = unit(n * np.where(n[:, 1:2] < 0, -1, 1) + np.array([0, 0.35, 0]))
        normals.append(np.repeat(n[:, None, :], 6, axis=1).reshape(-1,3))
        coords.append(corners.reshape(-1,3))
        uv = atlas[rng.integers(0, len(atlas), count)]
        maps.append(np.stack([uv[:, 0], uv[:, 1], (uv[:,1]+uv[:,2])/2, (uv[:,0]+uv[:,3])/2,
                              uv[:,3],uv[:,2]],1).reshape(-1,2))
        template = np.array([[0,1,2], [0,2,3], [3,2,5], [3,5,4]])
        faces.append((template + (np.arange(count)+k*count)[:,None,None]*6).reshape(-1,3))
    return tuple(np.concatenate(x) for x in [coords, normals, maps, faces])


def compress(pos, nor, uv, tri, limit):
    dest = np.empty(tri.size, dtype=np.uint32)
    n = mo.simplify(dest, np.ascontiguousarray(tri.flatten(), dtype=np.uint32),
                    np.ascontiguousarray(pos, dtype=np.float32), target_index_count=limit*3, target_error=0.015)
    keep, inverse = np.unique(dest[:n], return_inverse=True)
    return pos[keep], nor[keep], uv[keep], inverse.reshape(-1, 3)


def generate(key, local, res, alpha_key):
    raw = metadata(key)
    spec = raw["gltf"]["1k"]["gltf"]
    name = key+".bin"
    doc = json.loads(fetch(spec["url"], CACHE/(key+".gltf"), spec).read_bytes())
    file = spec["include"][name]
    path = fetch(file["url"], CACHE/name, file)
    with path.open("rb") as f:
        assert hashlib.file_digest(f, "md5").hexdigest() == file["md5"]
    data = np.memmap(path, dtype="uint8", mode="r")
    out = ASSETS / "models" / local
    out.mkdir(parents=True, exist_ok=True)
    paths = {}

    def asset(filename, item):
        p = out / filename
        fetch(item["url"], p, item)
        paths[p.relative_to(ASSETS).as_posix()] = dict(source=item["url"],size=p.stat().st_size,
                                                        sha256=hashlib.sha256(p.read_bytes()).hexdigest())
    for im in doc['images']:
        old = im['uri']
        quality = res if ('twig' in old or 'leaves' in old) else '1k'
        im['uri'] = old.replace('_1k.', '_'+quality+'.')
        entry = raw["gltf"][quality]["gltf"]["include"][im["uri"]]
        asset(im['uri'], entry)
    if key == "tree_small_02":
        # The original atlas extends stems into the padding of each island.
        # Recover the actual silhouette directly from the full source geometry.
        exe = "dreamlight.exe" if os.name == "nt" else "dreamlight"
        cli = os.environ.get("DREAMLIGHT_CLI", CACHE.parent / "target" / "release" / exe)
        png = out / "alpha.png"
        subprocess.run([cli, "silhouette", CACHE / (key + ".gltf"), "--material", key+"_leaves",
                        "--size", "1024", "-o", png], check=True)
        paths[png.relative_to(ASSETS).as_posix()] = dict(source=spec["url"], generated="silhouette",
            size=png.stat().st_size, sha256=hashlib.sha256(png.read_bytes()).hexdigest())
    elif alpha_key:
        asset("alpha.png", raw[alpha_key][res]['png'])
    def read(index):
        a = doc["accessors"][index]
        b = doc["bufferViews"][a["bufferView"]]
        off = b.get("byteOffset", 0)+a.get("byteOffset", 0)
        dim = {"VEC2": 2, "VEC3": 3, "VEC4": 4, "SCALAR": 1}[a['type']]
        typ = {5126: "f4", 5125: "u4", 5123: "u2", 5121: "u1"}[a['componentType']]
        return np.frombuffer(data, dtype=typ, count=a['count']*dim, offset=off).reshape(-1, dim)
    result = copy.deepcopy(doc)
    result['asset'] = dict(version="2.0", generator="Dreamlight forest cooker", copyright="CC0, Poly Haven contributors")
    result['accessors'], result['bufferViews'] = [], []
    package = bytearray()
    def write(arr, typ):
        assert typ in ["VEC2","VEC3","SCALAR"]
        dest = np.ascontiguousarray(arr,dtype=np.uint32 if typ=="SCALAR" else np.float32)
        result['bufferViews'].append(dict(buffer=0,byteLength=dest.nbytes, byteOffset=len(package)))
        package.extend(dest.tobytes())
        ac = dict(bufferView=len(result['bufferViews'])-1, type=typ, count=len(dest),
                  componentType=5125 if typ=="SCALAR" else 5126)
        if typ=="VEC3":
            ac.update(min=dest.min(0).tolist(), max=dest.max(0).tolist())
        result['accessors'].append(ac)
        return len(result['accessors'])-1

    for idx, mesh in enumerate(result['meshes']):
        mesh['name'] = local.title()+" "+str(idx+1)
        for p in mesh['primitives']:
            mat = doc['materials'][p['material']]
            tex = mat['pbrMetallicRoughness']['baseColorTexture']
            transform = tex.get('extensions',{}).get('KHR_texture_transform',{})
            a = p['attributes']
            pos = read(a['POSITION'])
            nor = read(a['NORMAL'])
            tri = read(p['indices']).reshape(-1,3)
            channel = 'TEXCOORD_'+str(tex.get('texCoord',0))
            if channel in a:
                uv = read(a[channel]) * np.array(transform.get('scale',[1,1])) + np.array(transform.get('offset',[0,0]))
            else:
                # A source variant uses object-generated coordinates. Reconstruct a cylindrical mapping.
                uv = np.column_stack([np.arctan2(pos[:,2],pos[:,0])/np.pi+0.5, -pos[:,1]*0.52])
            count = len(tri)
            levels = []
            if key == "tree_small_02" and mat["name"].endswith("_leaves"):
                pos, nor, uv, tri, *levels = broadleaf(pos, nor, uv, tri)
            elif mat['name'].endswith('_twig'):
                pos, nor, uv, tri = sprays(pos, uv, tri)
            else:
                limit = 110000 if 'leaves' in mat['name'] else 14500 if 'trunk' in mat['name'] else 10000
                if local == 'bark_chips':
                    limit = 1100
                elif local == 'exposed_root':
                    limit = 6800
                    pos = pos - np.array([0, 0, 1.15])
                if len(tri)>limit:
                    pos, nor, uv, tri = compress(pos,nor,uv,tri,limit)
            print(local,idx,mat['name'],count,'->',len(tri),flush=True)
            p['attributes'] = {'POSITION':write(pos,"VEC3"),'NORMAL':write(nor,"VEC3"),'TEXCOORD_0':write(uv,"VEC2")}
            p['indices'] = write(tri.flatten(),"SCALAR")
            if levels:
                p.setdefault("extras", {})["dreamlight_lods"] = [write(t.flatten(), "SCALAR") for t in levels]

    for mat in result['materials']:
        if mat.get("alphaMode")=="BLEND":
            mat.update(alphaMode="MASK",alphaCutoff=0.37)
        for parent in [mat, mat['pbrMetallicRoughness']]:
            for k,v in parent.items():
                if k.endswith('Texture') and isinstance(v,dict):
                    v.pop("texCoord",None)
                    v.pop("extensions",None)
    for field in ('extensionsRequired','extensionsUsed'):
        if field in result:
            result[field] = [v for v in result[field] if v != "KHR_texture_transform"]
            if not result[field]:
                del result[field]
    result['buffers']=[dict(byteLength=len(package),uri=local+".bin")]
    (out/(local+".bin")).write_bytes(package)
    (out/(local+".gltf")).write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8",newline="\n")
    database = json.loads((CACHE / "assets.json").read_bytes())
    return dict(license="CC0-1.0", artists=list(database[key]["authors"]),url="https://polyhaven.com/a/"+key,
                derivation="tools/build_forest_library.py", sources=[spec['url'], file['url']],files=paths)

if __name__ == "__main__":
    index = ASSETS / "sources.json"
    sources = json.loads(index.read_bytes())
    for args in [('fir_tree_01','noble_fir','2k','twig_alpha'),('tree_small_02','hazel_tree','1k','leaves_alpha'),
                 ('bark_debris_01','bark_chips','1k',None), ('single_root','exposed_root','1k',None)]:
        sources[args[1]] = generate(*args)
    index.write_text(json.dumps(sources, indent=2)+"\n", encoding='utf8')
