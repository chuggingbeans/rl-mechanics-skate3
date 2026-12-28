"""Blender (5.x) headless exporter: the skate 3 CE plugin's static mesh format `.s3mesh` (+ PNG textures embedded).

For each model (octane, dominus, ball) in `--assets-root`:
  * imports the FBX, fits it to its real Rocket League hitbox (same scale/offset as blender_convert_models.py),
    decimates it to a game-friendly triangle count and triangulates it;
  * writes `<out>/<name>.s3mesh`: magic "S3MSH1\\0\\0", u32 vertex_count, index_count, material_count, texture_count;
    textures (u32 name_len, name, u32 png_len, png bytes); materials (u32 name_len, name, u32 texture, u32 first_index,
    u32 index_count); vertices (f32 position[3], normal[3], uv[2]) in the game's model space (metres, +Y up: the core
    frame's +X forward, +Y lateral, +Z up with Y and Z swapped); u32 indices. UVs are top-down (v = 1 - Blender v), so
    they match assets::decode_image_memory's RGBA8 rows.

Usage:
  blender -b --python blender_export_s3mesh.py -- [--assets-root DIR] [--out DIR]

The models and textures are third-party assets and are never stored in this repository.
"""
import json
import struct
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector

UU = 0.01

HITBOXES = {
    "octane": {"length": 118.007, "width": 84.1994, "height": 36.1591, "forward": 13.8757, "elevation": 20.755},
    "dominus": {"length": 127.927, "width": 83.2799, "height": 31.3, "forward": 9.0, "elevation": 15.75},
}
BALL_RADIUS_UU = 91.25

# material name -> (texture key, PNG file in <root>/<name>/textures/)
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
    "ball": {
        "Mat.3": ("ball", "Tex_0117_3.png"),
        "Mat.4": ("ball", "Tex_0117_3.png"),
    },
}

# Decimate ratios (keeps the silhouette, cuts triangles for the ribbon pass which is non-indexed per frame).
DECIMATE = {"octane": 0.16, "dominus": 0.16, "ball": 0.40}


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    root = Path(r"D:\streamer-clips-2\rl-assets")
    out = root / "converted"
    i = 0
    while i < len(argv):
        if argv[i] == "--assets-root":
            root = Path(argv[i + 1]); i += 2
        elif argv[i] == "--out":
            out = Path(argv[i + 1]); i += 2
        else:
            raise SystemExit(f"unknown argument {argv[i]}")
    return root, out


def world_bbox(meshes):
    lo = Vector((1e30, 1e30, 1e30)); hi = Vector((-1e30, -1e30, -1e30))
    for ob in meshes:
        mw = ob.matrix_world
        for v in ob.data.vertices:
            p = mw @ v.co
            for k in range(3):
                lo[k] = min(lo[k], p[k]); hi[k] = max(hi[k], p[k])
    return lo, hi


def export(name, assets_root, out_dir, tire_png):
    folder = assets_root / name
    fbx = next((folder / "source").glob("*.fbx"))
    texdir = folder / "textures"
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=str(fbx))
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    assert meshes

    lo, hi = world_bbox(meshes)
    size = hi - lo
    center = (lo + hi) * 0.5
    if name == "ball":
        s = (2.0 * BALL_RADIUS_UU * UU) / ((size.x + size.y + size.z) / 3.0)
        offset = -center * s
    else:
        hb = HITBOXES[name]
        s = (hb["length"] * UU) / size.x
        offset = Vector((hb["forward"] * UU - center.x * s, -center.y * s, -lo.z * s))
    T = Matrix.Translation(offset) @ Matrix.Scale(s, 4)
    for ob in bpy.context.scene.objects:
        if ob.parent is None:
            ob.matrix_world = T @ ob.matrix_world
    bpy.context.view_layer.update()

    # Decimate + triangulate every mesh.
    ratio = DECIMATE[name]
    for ob in meshes:
        bpy.context.view_layer.objects.active = ob
        mod = ob.modifiers.new(name="Decimate", type="DECIMATE")
        mod.ratio = ratio
        mod.use_collapse_triangulate = True
        bpy.ops.object.modifier_apply(modifier=mod.name)
        tri = ob.modifiers.new(name="Tri", type="TRIANGULATE")
        bpy.ops.object.modifier_apply(modifier=tri.name)
    bpy.context.view_layer.update()

    # Materials -> textures (key -> (index, name, png bytes path))
    tex_map = TEXTURES[name]
    textures = []  # (name, path)
    tex_index = {}

    def texture_for(mat_name):
        key, filename = tex_map.get(mat_name, ("default", "__tire_dark.png"))
        if key not in tex_index:
            path = tire_png if filename == "__tire_dark.png" else texdir / filename
            if not path.is_file():
                path = tire_png
            tex_index[key] = len(textures)
            textures.append((key, path))
        return tex_index[key]

    # Gather triangles per material name.
    by_mat = {}
    for ob in meshes:
        me = ob.data
        mw = ob.matrix_world
        nmat = mw.to_3x3().inverted().transposed()
        me.calc_loop_triangles()
        uvs = me.uv_layers.active.data if me.uv_layers.active else None
        normals = me.corner_normals
        for tri in me.loop_triangles:
            mat = me.materials[tri.material_index] if tri.material_index < len(me.materials) and me.materials[tri.material_index] else None
            mat_name = mat.name if mat else "default"
            verts = []
            for li in tri.loops:
                vi = tri.vertices[len(verts)] if len(verts) < len(tri.vertices) else None
                co = mw @ me.vertices[me.loops[li].vertex_index].co
                n = (nmat @ Vector(normals[li].vector)).normalized()
                uv = uvs[li].uv if uvs else Vector((0.0, 0.0))
                # Blender Z-up -> game Y-up (x, z, y); UV top-down (v = 1 - v_blender).
                verts.append(((co.x, co.z, co.y), (n.x, n.z, n.y), (uv.x, 1.0 - uv.y)))
            by_mat.setdefault(mat_name, []).append(verts)

    # Materials in a stable order (by name), each a contiguous index range.
    vertices = bytearray()
    indices = bytearray()
    materials = []
    vertex_count = 0
    index_count = 0
    for mat_name in sorted(by_mat.keys()):
        tris = by_mat[mat_name]
        ti = texture_for(mat_name)
        first = index_count
        for tri in tris:
            for (p, n, uv) in tri:
                vertices += struct.pack("<8f", p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1])
                indices += struct.pack("<I", vertex_count)
                vertex_count += 1
                index_count += 1
        materials.append((mat_name, ti, first, index_count - first))

    payload = bytearray()
    payload += b"S3MSH1\0\0"
    payload += struct.pack("<4I", vertex_count, index_count, len(materials), len(textures))
    for key, path in textures:
        data = path.read_bytes()
        nb = key.encode("utf-8")
        payload += struct.pack("<I", len(nb)) + nb + struct.pack("<I", len(data)) + data
    for mat_name, ti, first, count in materials:
        nb = mat_name.encode("utf-8")
        payload += struct.pack("<I", len(nb)) + nb + struct.pack("<3I", ti, first, count)
    payload += vertices + indices

    out_path = out_dir / f"{name}.s3mesh"
    out_path.write_bytes(payload)
    print(f"S3MESH {name}: {vertex_count} vertices, {index_count // 3} triangles, {len(materials)} materials "
          f"({', '.join(m[0] for m in materials)}), {len(textures)} textures ({', '.join(k for k, _ in textures)}) "
          f"-> {out_path.name} ({len(payload)} bytes)")
    return {"file": out_path.name, "bytes": len(payload), "vertices": vertex_count, "triangles": index_count // 3,
            "materials": [m[0] for m in materials], "textures": [k for k, _ in textures]}


def main():
    root, out = parse_args()
    out.mkdir(parents=True, exist_ok=True)
    tire_png = root / "tire_dark.png"
    if not tire_png.is_file():
        raise SystemExit(f"missing {tire_png} (a small dark PNG for tires/glass)")
    entry = {}
    for name in ("octane", "dominus", "ball"):
        entry[name] = export(name, root, out, tire_png)
    manifest = out / "s3mesh.json"
    old = {}
    if manifest.is_file():
        try:
            old = json.loads(manifest.read_text(encoding="utf-8"))
        except Exception:
            old = {}
    old.update(entry)
    manifest.write_text(json.dumps(old, indent=2), encoding="utf-8")
    print("S3MESH wrote", manifest)


if __name__ == "__main__":
    main()
