# rl-mechanics-skate3

**Skate 3 Community Edition plugin** that puts a Rocket League car and ball on any Skate 3 map
(University, Downtown, custom maps — anywhere free roam works). The normal skater stays default
until you spawn and enter the car.

Built on the engine-agnostic [rl_mechanics](https://github.com/chuggingbeans/rl-mechanics)
framework (real Rocket League mechanics ported from RocketSim). This repository holds only the
Skate 3 adapter, plugin pack and docs; the framework knows nothing about Skate 3.

> **Status (v0.1.0).** Plugin ABI v1 C ABI table, game state machine, spawning, instant
> enter/exit, 120 Hz car + ball physics against the map's own collision, real Octane/Dominus
> hitboxes, car–ball hits with Rocket League's extra hit impulse, chase camera, HUD, Mods page
> settings, hidden-run test scripts and the `.sce` pack build all work and have been run in
> Skate 3 CE (hidden University runs: spawn, enter, boost to 2300 uu/s, jump, exit; ball spawned,
> hit by the car at 905 uu/s). The car and ball are now **visible**: the CE host gained an appended
> `draw_mesh` field (ABI stays v1; host size 56 -> 64 bytes) and the mod queues the parked car and
> ball every frame, so they show in both skater and car modes. See [`docs/SKATE3_PLUGIN.md`](docs/SKATE3_PLUGIN.md).

## Install (dev)

The launcher imports only signed `.sce` packs; for development, put the pack folder beside the
game's other plugins:

```bash
python crates/rl_mechanics_skate3/tools/build_pack.py --install "D:/Skate3CE-fixed/Gamedata/plugins"
```

That builds `RocketLeague.sce` in `dist/` and copies the unpacked pack to
`Gamedata/plugins/rocket-league/` (a folder put there by hand is left alone by the launcher).
To include the car/ball models, convert the FBX assets first (`blender_convert_models.py` to GLB,
scaled to the real hitboxes, records `models.json`; `blender_export_s3mesh.py` to `.s3mesh` with
embedded PNG textures), then build with `--assets-dir <converted dir>`:

```bash
python crates/rl_mechanics_skate3/tools/build_pack.py --assets-dir <converted dir> --out <dist> --install <game>/gamedata/plugins
```

It comes switched on when the pack is in the game's plugins folder (`"default_on": true` in
`info.json`); switch it off under **Game Settings > Mods > Rocket League Mechanics > Enabled**
(or launch with `--mod rocket-league=off` / `=on`). It works in free roam (not in challenges,
cutscenes, Replay Editor, Edit Skater, the park editor, demos or online challenge rounds) — same
rules as every plugin.

## Controls

**On foot** (Skate 3 plays normally; the plugin only listens):

| Input | Action |
|---|---|
| `F5` / D-pad Up | spawn (or move) the car 3.6 m ahead on the ground |
| `F6` / D-pad Down | spawn / reset the ball 2.6 m ahead |
| `F7` / D-pad Left/Right | switch car model Octane ↔ Dominus |
| `F` / `Enter` / pad `Y` | enter the car when within 2.5 m of its hitbox (instant) |

**In the car** (chase camera + HUD):

| Input | Action |
|---|---|
| `W`/`S`, triggers, left stick Y | throttle / reverse (boost also counts as throttle) |
| `A`/`D`, left stick X | steer |
| `Space` / `A` | jump (hold for height; in air = double jump / dodge) |
| `Shift` / `X` / `RB` | boost |
| `C` / `Ctrl` / `B` | handbrake / powerslide |
| `Q` / `E` / D-pad Left / Right | air roll left / right (handbrake + steer also free-rolls in air) |
| Arrow keys / right stick | pitch (up/down), yaw (left/right) |
| `F6` / D-pad Down | reset the ball 2.6 m ahead of the car |
| `F8` / D-pad Up | recover: drop the car upright on the ground below |
| `F` / `Enter` / pad `Y` | leave the car; skater is put on foot beside it; the car parks |

**Mod page settings:** Car (`Octane` / `Dominus`), Start Boost (`100` / `33`), Chase Camera
(`Close` / `Normal` / `Far`).

## What it does

* **Any map:** the car's ground probe, landing rays, hitbox hull sweeps and the ball's sphere
  sweep all go through `host->sweep` (the game's own collision), so ground, walls, props and
  custom maps work without any map data.
* **Real hitboxes:** Octane `118.007 × 84.1994 × 36.1591` uu (centre `13.8757` forward, `20.755`
  up, wheels `12.5`/`15.0`) and Dominus `127.927 × 83.2799 × 31.3` (centre `9.0` forward, `15.75`
  up, wheels `12.0`/`13.5`) — RocketSim `CarConfig` minus Bullet's 2.5 uu margin, matching public
  RL hitbox tables. The box stops the car against walls/props (8 corner sweeps) and is the shape
  the ball hits (`collide_car_ball` in the framework: mass 180:30, RocketSim `Ball::_OnHit`
  extra hit impulse).
* **Driving:** full `rl_mechanics` car model at 120 Hz — throttle/brake/steer curves, handbrake,
  boost, jump, double jump, dodge (flip), flip-cancel, air control, gravity, speed/spin caps.
* **Ball:** full ball model (drag, bounce restitution/friction, spin-curved bounces, caps) and it
  keeps rolling on the map while you are back on the skater.
* **Enter/exit:** the skater is untouched in skater mode; entering takes over the view/camera and
  hides the skater (game `possess`, no animation); exiting puts the skater on free ground beside
  the car (probed with the host sweep), parks the car and hands the view back.
* **Camera & HUD:** chase camera follows the car (Close/Normal/Far profiles), HUD shows car name,
  speed in uu/s and m/s, boost % and `SUPERSONIC`.

## Verified in Skate 3 CE

Hidden runs with screenshots: the parked Octane beside the skater, the Octane in the chase camera
while driving (HUD: `Octane 2300 uu/s (23.0 m/s) Boost 0% SUPERSONIC`), and the ball (RL ball
diameter 1.825 m vs car length 1.18 m) with its texture. Hidden test aid unchanged:
`SKATE3_PLUGIN_TEST="drive|ball|spawn"`.

## Not there yet
* **Visuals now work** — the CE host's appended `draw_mesh` hook draws the car and ball (Octane /
  Dominus `.s3mesh` + embedded PNG textures) every frame, in both skater and car modes; nothing is
  drawn while the mod is disabled. Converted models go in `mod/models/` (`.glb` + `.s3mesh`),
  copied by the pack build from a local `--assets-dir` (third-party assets are not in this repo).
* No skater-on-foot prompt text while near the car (ABI v1 only draws HUD while possessing).
* Car–world hits cancel velocity into the surface (no wall bounce/tumble); no wall-riding.
* Car–ball friction/spin and car rotation from hits are not modelled (framework side).
* No car–skater or car–car collision; the skater's own movement stays Skate 3's.

## Repository layout

```
crates/rl_mechanics_skate3/          Rust cdylib + rlib (the plugin)
  src/abi.rs                         Skate 3 CE plugin ABI v1 structs + exported s3_plugin_api + callbacks (draw_mesh appended)
  src/host.rs                        Host trait over host->sweep/log, WorldAdapter (core CollisionWorld); Host::draw_mesh
  src/game.rs                        state machine: skater/car modes, spawning, enter/exit, ticks, camera, HUD, submit_draws()
  tests/plugin_tests.rs              13 integration tests + 4 unit tests = 17 (incl. draw hook + old 56-byte host compat)
  pack/                              info.json, thumb.png, README.txt staged into RocketLeague.sce
  tools/build_pack.py                release build (static CRT) -> dist/RocketLeague.sce + optional --install; copies .s3mesh too
  tools/blender_export_s3mesh.py     Blender: export a game static mesh (.s3mesh) + embedded PNG textures
docs/SKATE3_PLUGIN.md                design, ABI notes, implementation status, testing, draw hook
```

## Build & test

```bash
cargo test -p rl_mechanics_skate3          # 4 unit + 13 integration tests = 17
python crates/rl_mechanics_skate3/tools/build_pack.py            # release DLL + dist/RocketLeague.sce
```

The framework dependency is pinned by git revision in the root `Cargo.toml`.

### Hidden-run test aid

`SKATE3_PLUGIN_TEST="drive"` (spawn, enter, boost+jump+dodge, report, exit), `"ball"` (spawn car
+ ball, drive into the ball) or `"spawn"` (enter/exit placement) drives a hidden run with no
input and logs state every 0.5 s as `PLUGIN rocket-league: ...`. Example:

```powershell
$env:SKATE3_PLUGIN_TEST='drive'
& 'D:\Skate3CE-fixed\skate 3.exe' --hidden --mute-audio --no-controller --menu-open 0 --frames 280 `
  --mod rocket-league=on --plugins-dir '<repo>/dist' --profile-dir <scratch>\profile `
  --career-progress-save <scratch>\career.s3host --config <scratch>\config.ini
```

## Licence

MIT (see `LICENSE`). Not affiliated with Psyonix / Epic Games or the Skate 3 Community Edition
authors. The `rl_mechanics` framework is MIT; Skate 3 CE plugin ABI header is GPL-3.0-only
(`skate3/modding/plugin_abi.h`), re-implemented here as plain C-layout Rust types.
