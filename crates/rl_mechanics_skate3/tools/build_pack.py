#!/usr/bin/env python3
"""Build RocketLeague.sce (Skate 3 Community Edition plugin pack) and install it for a dev run.

Usage:
    python crates/rl_mechanics_skate3/tools/build_pack.py [--no-build] [--install PLUGINS_DIR]
                                                         [--assets-dir DIR] [--out DIR] [--slim]

* Builds `rl_mechanics_skate3` in release mode with the static C runtime (the plugin must not
  need a VC++ redistributable). `--no-build` reuses target/release/rl_mechanics_skate3.dll.
* Stages `dist/RocketLeague/` (info.json, thumb.png, README.txt, mod/plugin.dll) and zips
  `dist/RocketLeague.sce` with those files at the zip root.
* `--install PLUGINS_DIR` copies the unpacked pack to `<PLUGINS_DIR>/rocket-league/`, e.g.
  `<game folder>/gamedata/plugins` (where the game reads plugin packs) or a dev `plugins` folder.
* `--assets-dir DIR`: optional folder with converted model assets (octane/dominus/ball `.glb` and
  `.s3mesh`, `models.json`, `s3mesh.json`) copied into `mod/models/`. They are third-party assets
  and are never stored in this repository.
* `--slim`: leave the `.glb` source models and `models.json` out of the pack (the game only reads
  the `.s3mesh` meshes + embedded textures): ~9 MB instead of ~20 MB, easy to share.
"""
import argparse
import os
import shutil
import subprocess
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
CRATE = HERE.parent
REPO = CRATE.parents[1]
PACK_SRC = CRATE / "pack"
PACK_ID = "rocket-league"
DEFAULT_DIST = REPO / "dist"
DLL_NAME = "rl_mechanics_skate3.dll"


def build_release():
    env = dict(os.environ)
    env["RUSTFLAGS"] = (env.get("RUSTFLAGS", "") + " -C target-feature=+crt-static").strip()
    print("cargo build -p rl_mechanics_skate3 --release (static CRT)")
    subprocess.run(
        ["cargo", "build", "-p", "rl_mechanics_skate3", "--release"],
        cwd=REPO,
        env=env,
        check=True,
    )


def stage_pack(dist: Path, assets_dir: Path | None, slim: bool = False) -> Path:
    pack = dist / "RocketLeague"
    if pack.exists():
        shutil.rmtree(pack)
    (pack / "mod").mkdir(parents=True)

    for name in ("info.json", "thumb.png", "README.txt"):
        src = PACK_SRC / name
        if not src.is_file():
            raise SystemExit(f"missing pack file: {src}")
        shutil.copy2(src, pack / name)

    dll = REPO / "target" / "release" / DLL_NAME
    if not dll.is_file():
        raise SystemExit(f"missing built DLL: {dll} (run without --no-build)")
    shutil.copy2(dll, pack / "mod" / "plugin.dll")

    if assets_dir is not None:
        models = pack / "mod" / "models"
        models.mkdir(parents=True, exist_ok=True)
        mesh_names = ("ball.s3mesh", "arena.s3mesh", "boostpad_big.s3mesh", "boostpad_small.s3mesh",
                      "boostflame.s3mesh", "octane_body.s3mesh", "octane_wheel.s3mesh",
                      "dominus_body.s3mesh", "dominus_wheel.s3mesh")
        other_names = ("octane.glb", "dominus.glb", "ball.glb", "models.json", "s3mesh.json", "car_parts.json")
        for name in mesh_names + other_names:
            if slim and (name.endswith(".glb") or name in ("models.json", "s3mesh.json", "car_parts.json")):
                continue
            src = assets_dir / name
            if src.is_file():
                shutil.copy2(src, models / name)
                print(f"  + mod/models/{name} ({src.stat().st_size} bytes)")
        if not any(models.iterdir()):
            models.rmdir()

        sounds_src = assets_dir / "sounds"
        if sounds_src.is_dir():
            sounds = pack / "mod" / "sounds"
            sounds.mkdir(parents=True, exist_ok=True)
            for src in sorted(sounds_src.glob("*.wav")):
                shutil.copy2(src, sounds / src.name)
                print(f"  + mod/sounds/{src.name} ({src.stat().st_size} bytes)")
            if not any(sounds.iterdir()):
                sounds.rmdir()
    return pack


def zip_pack(dist: Path, pack: Path) -> Path:
    sce = dist / "RocketLeague.sce"
    if sce.exists():
        sce.unlink()
    with zipfile.ZipFile(sce, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for path in sorted(pack.rglob("*")):
            if path.is_file():
                z.write(path, path.relative_to(pack).as_posix())
    return sce


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--no-build", action="store_true", help="reuse target/release DLL")
    ap.add_argument("--install", metavar="PLUGINS_DIR", help="copy the pack to <PLUGINS_DIR>/rocket-league")
    ap.add_argument("--assets-dir", metavar="DIR", help="copy converted models into mod/models/")
    ap.add_argument("--out", metavar="DIR", default=str(DEFAULT_DIST), help="output folder for .sce and staging")
    ap.add_argument("--slim", action="store_true", help="leave the .glb source models and models.json out (smaller .sce)")
    args = ap.parse_args()

    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    if not args.no_build:
        build_release()
    assets = Path(args.assets_dir).resolve() if args.assets_dir else None
    pack = stage_pack(out, assets, slim=args.slim)
    sce = zip_pack(out, pack)
    print(f"pack: {pack}")
    print(f"sce : {sce} ({sce.stat().st_size} bytes)")

    if args.install:
        plugins = Path(args.install).resolve()
        target = plugins / PACK_ID
        if target.exists():
            shutil.rmtree(target)
        plugins.mkdir(parents=True, exist_ok=True)
        shutil.copytree(pack, target)
        print(f"installed: {target}")


if __name__ == "__main__":
    main()
