#!/usr/bin/env python3
"""Split the combined car .glb into body + (one) wheel .s3mesh parts.

Pure Python (no Blender). Reads octane.glb / dominus.glb and emits:
  octane_body.s3mesh, octane_wheel.s3mesh, dominus_body.s3mesh, dominus_wheel.s3mesh
into --out, plus car_parts.json with the measured wheel hub centres (car-local engine metres).

The wheel mesh is taken from the FL wheel node, re-centered at its hub (origin at hub centre,
axle along engine +Z), and reused for all four wheels. Run:
  python crates/rl_mechanics_skate3/tools/glb_split_car.py --out D:\\...\\converted
"""
import argparse, json, struct, os
from pathlib import Path
import numpy as np

MAGIC = b"S3MSH1\0\0"
ASSETS = Path(r"D:\streamer-clips-2\rl-assets")

TEXTURES = {
    "octane": {
        "Octane Chassis": ("chassis", "Octane_Chasis_Map.png"),
        "Octane Body": ("body", "png_RocketLeague_W2048_H2048_F894720068_T_.png"),
        "Paint": ("body", "png_RocketLeague_W2048_H2048_F894720068_T_.png"),
        "Window": ("glass", "__tire_dark.png"),
        "Headlights": ("body", "png_RocketLeague_W2048_H2048_F894720068_T_.png"),
        "Dieci Rim": ("wheel", "png_RocketLeague_W512_H512_F827611204_T_0X.png"),
        "Dieci Tread": ("wheel", "png_RocketLeague_W512_H512_F827611204_T_0X.png"),
    },
    "dominus": {
        "Dominus Chassis": ("chassis", "MuscleChassis_D.png"),
        "Dominus Body": ("body", "MuscleChassis_D.png"),
        "Paint": ("body", "MuscleChassis_D.png"),
        "Window": ("glass", "__tire_dark.png"),
        "Headlights": ("body", "MuscleChassis_D.png"),
        "Cristiano": ("wheel", "__tire_dark.png"),
        "Tread": ("wheel", "__tire_dark.png"),
    },
}

def load_glb(path):
    data = open(path, "rb").read()
    off = 12; jc = None; bc = None
    while off < len(data):
        clen, ctype = struct.unpack("<II", data[off:off+8]); off += 8
        chunk = data[off:off+clen]; off += clen
        if ctype == 0x4E4F534A: jc = chunk
        elif ctype == 0x004E4942: bc = chunk
    return json.loads(jc), bc

def node_matrix(n):
    M = np.eye(4)
    if "matrix" in n:
        m = n["matrix"]; M = np.array(m, dtype=float).reshape(4, 4).T
    else:
        t = n.get("translation", [0, 0, 0])
        r = n.get("rotation", [0, 0, 0, 1])
        s = n.get("scale", [1, 1, 1])
        x, y, z, w = r
        R = np.array([
            [1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)],
            [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)],
            [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)],
        ], dtype=float)
        si = np.array(s, dtype=float).reshape(3) if isinstance(s, list) else np.full(3, float(s))
        M[:3, :3] = R * si[None, :]
        M[:3, 3] = np.array(t, dtype=float)
        M[3, 3] = 1.0
    return M

def read_acc(gltf, binbuf, aid):
    acc = gltf["accessors"][aid]
    bv = gltf["bufferViews"][acc["bufferView"]]
    off = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
    ctype = acc["componentType"]; count = acc["count"]; typ = acc["type"]
    ncomp = {"SCALAR":1,"VEC2":2,"VEC3":3,"VEC4":4}[typ]
    if ctype == 5126:  # float
        arr = np.frombuffer(binbuf[off:off+count*ncomp*4], dtype="<f4").reshape(count, ncomp)
        return arr.copy()
    if ctype == 5123:  # ushort
        arr = np.frombuffer(binbuf[off:off+count*ncomp*2], dtype="<u2").reshape(count, ncomp)
        return arr.astype(np.float64).copy()
    if ctype == 5125:  # uint
        arr = np.frombuffer(binbuf[off:off+count*ncomp*4], dtype="<u4").reshape(count, ncomp)
        return arr.astype(np.float64).copy()
    raise ValueError("unsupported componentType %d" % ctype)

def parse_primitive(gltf, binbuf, prim):
    pos = read_acc(gltf, binbuf, prim["attributes"]["POSITION"])
    if "NORMAL" in prim["attributes"]:
        nor = read_acc(gltf, binbuf, prim["attributes"]["NORMAL"])
    else:
        nor = np.zeros_like(pos)
    if "TEXCOORD_0" in prim["attributes"]:
        uv = read_acc(gltf, binbuf, prim["attributes"]["TEXCOORD_0"])
    else:
        uv = np.zeros((len(pos), 2), dtype=np.float64)
    if "indices" in prim:
        idx = read_acc(gltf, binbuf, prim["indices"]).reshape(-1).astype(np.int64)
    else:
        idx = np.arange(len(pos), dtype=np.int64)
    mat = prim.get("material")
    mat_name = gltf["materials"][mat]["name"] if mat is not None else "default"
    return pos, nor, uv, idx, mat_name

def tex_bytes_for(car, key_filename):
    # returns (key, png_bytes)
    key, filename = key_filename
    if filename == "__tire_dark.png":
        return key, (ASSETS / "tire_dark.png").read_bytes()
    texdir = ASSETS / car / "textures"
    return key, (texdir / filename).read_bytes()

def transform_body(pos, nor, M):
    A = M[:3, :3]
    AinvT = np.linalg.inv(A).T
    pos4 = np.hstack([pos, np.ones((len(pos), 1))])
    p2 = (M @ pos4.T).T[:, :3]
    n2 = (AinvT @ nor.T).T
    # normalize normals
    nn = np.linalg.norm(n2, axis=1, keepdims=True)
    nn[nn == 0] = 1.0
    n2 = n2 / nn
    return p2, n2

def transform_wheel_local(pos, nor, M):
    # linear part only (rotation*scale), no translation
    A = M[:3, :3]
    AinvT = np.linalg.inv(A).T
    p2 = (A @ pos.T).T
    n2 = (AinvT @ nor.T).T
    nn = np.linalg.norm(n2, axis=1, keepdims=True)
    nn[nn == 0] = 1.0
    n2 = n2 / nn
    return p2, n2

def build_mesh_by_mat(gltf, binbuf, node, M, local_mode):
    mesh = gltf["meshes"][node["mesh"]]
    by_mat = {}
    for prim in mesh["primitives"]:
        pos, nor, uv, idx, mat_name = parse_primitive(gltf, binbuf, prim)
        if local_mode:
            p2, n2 = transform_wheel_local(pos, nor, M)
        else:
            p2, n2 = transform_body(pos, nor, M)
        # flip UV v
        uv2 = uv.copy()
        uv2[:, 1] = 1.0 - uv2[:, 1]
        # iterate triangles
        tris_idx = idx.reshape(-1, 3)
        tri_list = []
        for a, b, c in tris_idx:
            tri = [
                ((float(p2[a,0]), float(p2[a,1]), float(p2[a,2])),
                  (float(n2[a,0]), float(n2[a,1]), float(n2[a,2])),
                  (float(uv2[a,0]), float(uv2[a,1]))),
                ((float(p2[b,0]), float(p2[b,1]), float(p2[b,2])),
                  (float(n2[b,0]), float(n2[b,1]), float(n2[b,2])),
                  (float(uv2[b,0]), float(uv2[b,1]))),
                ((float(p2[c,0]), float(p2[c,1]), float(p2[c,2])),
                  (float(n2[c,0]), float(n2[c,1]), float(n2[c,2])),
                  (float(uv2[c,0]), float(uv2[c,1]))),
            ]
            tri_list.append(tri)
        by_mat.setdefault(mat_name, []).extend(tri_list)
    return by_mat

def write_s3mesh(path, car, by_mat):
    # textures registry
    tex_index = {}
    textures = []  # (key, png_bytes)
    def get_tex(mat_name):
        key, filename = TEXTURES[car][mat_name]
        if key not in tex_index:
            k, png = tex_bytes_for(car, (key, filename))
            tex_index[k] = len(textures)
            textures.append((k, png))
        return tex_index[key]

    vertices = bytearray()
    indices = bytearray()
    materials = []
    vc = 0; ic = 0
    for mat_name in sorted(by_mat.keys()):
        tris = by_mat[mat_name]
        ti = get_tex(mat_name)
        first = ic
        for tri in tris:
            for (p, n, uv) in tri:
                vertices += struct.pack("<8f", p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1])
                indices += struct.pack("<I", vc)
                vc += 1; ic += 1
        materials.append((mat_name, ti, first, ic - first))

    payload = bytearray()
    payload += MAGIC
    payload += struct.pack("<4I", vc, ic, len(materials), len(textures))
    for key, png in textures:
        nb = key.encode("utf-8")
        payload += struct.pack("<I", len(nb)) + nb + struct.pack("<I", len(png)) + png
    for mat_name, ti, first, count in materials:
        nb = mat_name.encode("utf-8")
        payload += struct.pack("<I", len(nb)) + nb + struct.pack("<3I", ti, first, count)
    payload += vertices + indices
    Path(path).write_bytes(payload)
    print(f"S3MESH {path.name}: {vc} verts, {ic//3} tris, {len(materials)} mats ({', '.join(m[0] for m in materials)}), {len(textures)} tex -> {len(payload)} bytes")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=r"D:\streamer-clips-2\rl-assets\converted")
    ap.add_argument("--assets-dir", default=r"D:\streamer-clips-2\rl-assets")
    args = ap.parse_args()
    global ASSETS
    ASSETS = Path(args.assets_dir)
    out = Path(args.out); out.mkdir(parents=True, exist_ok=True)

    car_parts = {}
    for car in ["octane", "dominus"]:
        gltf, binbuf = load_glb(ASSETS / "converted" / (car + ".glb"))
        nodes = gltf["nodes"]
        body_node = next(n for n in nodes if n["name"].lower().startswith(car))
        wheel_nodes = [n for n in nodes if ("Dieci" in n["name"]) or ("Cristiano" in n["name"])]
        fl_node = next(n for n in wheel_nodes if "FL" in n["name"])
        # hubs = node translations of all wheels, but we report measured. Use all four.
        hubs = {}
        for n in wheel_nodes:
            t = n.get("translation", [0,0,0])
            hubs[n["name"]] = [float(x) for x in t]
        # canonical order: rear-right, rear-left, front-right, front-left (Z +,-,+,-)
        # build list from wheel nodes sorted by x desc then z desc
        ordered = sorted(wheel_nodes, key=lambda n: (n["translation"][0], -n["translation"][2]))
        hub_list = [[float(x) for x in n["translation"]] for n in ordered]

        M_body = node_matrix(body_node)
        body_by_mat = build_mesh_by_mat(gltf, binbuf, body_node, M_body, local_mode=False)

        M_wheel = node_matrix(fl_node)
        wheel_by_mat = build_mesh_by_mat(gltf, binbuf, fl_node, M_wheel, local_mode=True)

        write_s3mesh(out / (car + "_body.s3mesh"), car, body_by_mat)
        write_s3mesh(out / (car + "_wheel.s3mesh"), car, wheel_by_mat)

        car_parts[car] = {
            "body": car + "_body.s3mesh",
            "wheel": car + "_wheel.s3mesh",
            "wheel_source_node": fl_node["name"],
            "wheels_symmetric": True,
            "wheel_hub_centres_m": hub_list,
        }
        print(car, "hubs (ordered rear->front, Z +/-):")
        for h in hub_list:
            print("   ", [round(x, 6) for x in h])

    (out / "car_parts.json").write_text(json.dumps(car_parts, indent=2), encoding="utf-8")
    print("wrote", out / "car_parts.json")

if __name__ == "__main__":
    main()
