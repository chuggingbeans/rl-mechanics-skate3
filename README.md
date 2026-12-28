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
> hit by the car at 905 uu/s). **Not drawn yet:** plugin ABI v1 has no 3D draw hook — only camera,
> HUD, placement and sweeps — so the car and ball are simulated invisibly until the host exposes a
> draw-mesh capability (or a built-in fork does). See [`docs/SKATE3_PLUGIN.md`](docs/SKATE3_PLUGIN.md).

## Install (dev)

The launcher imports only signed `.sce` packs; for development, put the pack folder beside the
game's other plugins:

```bash
python crates/rl_mechanics_skate3/tools/build_pack.py --install "D:/Skate3CE-fixed/Gamedata/plugins"
```

That builds `RocketLeague.sce` in `dist/` and copies the unpacked pack to
`Gamedata/plugins/rocket-league/` (a folder put there by hand is left alone by the launcher).
Enable it in **Game Settings > Mods > Rocket League Mechanics > Enabled**, or launch with
`--mod rocket-league=on`. It works in free roam (not in challenges, cutscenes, Replay Editor,
Edit Skater, the park editor, demos or online challenge rounds) — same rules as every plugin.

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

## Not there yet

* **No visuals for the car/ball** — plugin ABI v1 has no draw-mesh call; see
  [`docs/SKATE3_PLUGIN.md`](docs/SKATE3_PLUGIN.md) for the model pipeline and the ABI extension
  needed. Converted GLBs (FBX models scaled to the hitboxes) go in `mod/models/`, which the pack
  script copies from a local `--assets-dir` (third-party assets are not in this repo).
* No skater-on-foot prompt text while near the car (ABI v1 only draws HUD while possessing).
* Car–world hits cancel velocity into the surface (no wall bounce/tumble); no wall-riding.
* Car–ball friction/spin and car rotation from hits are not modelled (framework side).
* No car–skater or car–car collision; the skater's own movement stays Skate 3's.

## Repository layout

```
crates/rl_mechanics_skate3/          Rust cdylib + rlib (the plugin)
  src/abi.rs                         Skate 3 CE plugin ABI v1 structs + exported s3_plugin_api + callbacks
  src/host.rs                        Host trait over host->sweep/log, WorldAdapter (core CollisionWorld)
  src/game.rs                        state machine: skater/car modes, spawning, enter/exit, ticks, camera, HUD, tests scripts
  tests/plugin_tests.rs              12 integration tests against a fake world + C ABI round trip
  pack/                              info.json, thumb.png, README.txt staged into RocketLeague.sce
  tools/build_pack.py                release build (static CRT) -> dist/RocketLeague.sce + optional --install
docs/SKATE3_PLUGIN.md                design, ABI notes, implementation status, testing, draw-hook plan
```

## Build & test

```bash
cargo test -p rl_mechanics_skate3          # 4 unit + 12 integration tests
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
