"""Blender (5.x) headless converter for the Skate 3 plugin's car and ball models.

For each model (octane, dominus, ball) in `--assets-root`:
  * imports the FBX from `<root>/<name>/source/*.fbx`;
  * rebuilds simple Principled materials with the textures from `<root>/<name>/textures/`;
  * uniformly scales and translates the model so it fits its real Rocket League hitbox
    (cars: length = hitbox length, hitbox centre aligned, wheels on the ground; ball: centre
    at the origin, diameter = 2 * 91.25 uu);
  * exports `<out>/<name>.glb` (textures embedded) and writes `<out>/models.json`.

Usage:
  blender -b --python blender_convert_models.py -- [--assets-root DIR] [--out DIR]

The models and textures are third-party assets and are never stored in this repository.
"""
import json
import math
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Vector

UU = 0.01  # metres per unreal unit

# Real Rocket League hitboxes (uu); same numbers as rl_mechanics::CarHitbox.
HITBOXES = {
    "octane": {"length": 118.007, "width": 84.1994, "height": 36.1591, "forward": 13.8757, "elevation": 20.755,
               "wheels": [12.5, 15.0]},
    "dominus": {"length": 127.927, "width": 83.2799, "height": 31.3, "forward": 9.0, "elevation": 15.75,
                "wheels": [12.0, 13.5]},
}
BALL_RADIUS_UU = 91.25

# material name -> texture file in <root>/<name>/textures/ (by keyword in the material name)
TEXTURES = {
    "octane": {
        "Octane Chassis": "Octane_Chasis_Map.png",
        "Octane Body": "png_RocketLeague_W2048_H2048_F894720068_T_.png",
        "Paint": "png_RocketLeague_W2048_H2048_F894720068_T_.png",
        "Window": "png_RocketLeague_W2048_H2048_F894720068_T_.png",
        "Headlights": "png_RocketLeague_W2048_H2048_F894720068_T_.png",
        "Dieci Rim": "png_RocketLeague_W512_H512_F827611204_T_0X.png",
        "Dieci Tread": "png_RocketLeague_W512_H512_F827611204_T_0X.png",
    },
    "dominus": {
        "Dominus Chassis": "MuscleChassis_D.png",
        "Dominus Body": "MuscleChassis_D.png",
        "Paint": "MuscleChassis_D.png",
        "Window": "MuscleChassis_D.png",
        "Headlights": "MuscleChassis_D.png",
    },
    "ball": {
        "Mat.3": "Tex_0117_3.png",
        "Mat.4": "Tex_0117_3.png",
    },
}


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
    lo = Vector((1e30, 1e30, 1e30))
    hi = Vector((-1e30, -1e30, -1e30))
    for ob in meshes:
        mw = ob.matrix_world
        for v in ob.data.vertices:
            p = mw @ v.co
            for k in range(3):
                lo[k] = min(lo[k], p[k])
                hi[k] = max(hi[k], p[k])
    return lo, hi


def make_material(name, image_path):
    mat = bpy.data.materials.get(name) or bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    if image_path is not None and image_path.is_file():
        tex = nt.nodes.new("ShaderNodeTexImage")
        tex.image = bpy.data.images.load(str(image_path), check_existing=True)
        nt.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
        bsdf.inputs["Roughness"].default_value = 0.45
        bsdf.inputs["Metallic"].default_value = 0.0
    else:
        bsdf.inputs["Base Color"].default_value = (0.02, 0.02, 0.02, 1.0)
        bsdf.inputs["Roughness"].default_value = 0.8
    return mat


def convert(name, assets_root, out_dir):
    folder = assets_root / name
    fbx = next((folder / "source").glob("*.fbx"))
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=str(fbx))
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
    assert meshes, f"no meshes in {fbx}"

    lo, hi = world_bbox(meshes)
    size = hi - lo
    center = (lo + hi) * 0.5
    texdir = folder / "textures"

    # Rebuild materials with local textures.
    tex_map = TEXTURES[name]
    for mat in list(bpy.data.materials):
        if not mat.users:
            continue
        tex_name = tex_map.get(mat.name)
        if tex_name is None:
            # fall back to keyword match ("Tread", "Tire", "Rim" -> dark rubber)
            tex_name = None
        make_material(mat.name, texdir / tex_name if tex_name else None)

    # Fit to the target.
    if name == "ball":
        target_d = 2.0 * BALL_RADIUS_UU * UU
        s = target_d / ((size.x + size.y + size.z) / 3.0)
        offset = -center * s
    else:
        hb = HITBOXES[name]
        s = (hb["length"] * UU) / size.x
        offset = Vector((hb["forward"] * UU - center.x * s,
                         -center.y * s,
                         -lo.z * s))
    # Apply to root objects (all objects without a parent).
    T = Matrix.Translation(offset) @ Matrix.Scale(s, 4)
    for ob in bpy.context.scene.objects:
        if ob.parent is None:
            ob.matrix_world = T @ ob.matrix_world

    lo2, hi2 = world_bbox(meshes)
    out_glb = out_dir / f"{name}.glb"
    bpy.ops.export_scene.gltf(filepath=str(out_glb), export_format="GLB", export_apply=True)
    entry = {
        "file": out_glb.name,
        "glb_bytes": out_glb.stat().st_size,
        "source": fbx.name,
        "scale": round(s, 6),
        "offset": [round(v, 6) for v in offset],
        "source_bbox_min": [round(v, 4) for v in lo],
        "source_bbox_max": [round(v, 4) for v in hi],
        "fitted_bbox_min": [round(v, 4) for v in lo2],
        "fitted_bbox_max": [round(v, 4) for v in hi2],
        "fitted_size": [round(v, 4) for v in (hi2 - lo2)],
    }
    if name == "ball":
        entry["target"] = {"diameter_m": round(2.0 * BALL_RADIUS_UU * UU, 5), "radius_uu": BALL_RADIUS_UU}
    else:
        hb = HITBOXES[name]
        entry["target"] = {k: hb[k] for k in ("length", "width", "height", "forward", "elevation")}
    print(f"CONVERTED {name}: scale {s:.5f} offset {tuple(round(v, 4) for v in offset)} "
          f"fitted size {tuple(round(v, 4) for v in (hi2 - lo2))} -> {out_glb.name} ({out_glb.stat().st_size} bytes)")
    return entry


def main():
    root, out = parse_args()
    out.mkdir(parents=True, exist_ok=True)
    models = {}
    for name in ("octane", "dominus", "ball"):
        models[name] = convert(name, root, out)
    manifest = {
        "units": "metres",
        "frame": "Rocket League core frame, Blender space: +X forward, +Y lateral, +Z up; glTF export converts to +Y up",
        "uu_to_m": UU,
        "hitboxes_uu": {**HITBOXES, "ball": {"radius": BALL_RADIUS_UU}},
        "fit": "scale and offset are applied in the model's Blender space: p' = p * scale + offset",
        "models": models,
    }
    (out / "models.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print("wrote", out / "models.json")


if __name__ == "__main__":
    main()
