# rl-mechanics-skate3

**Skate 3 Community Edition plugin** that puts a Rocket League car and ball on any Skate 3 map
(University, Downtown, custom maps — anywhere free roam works). The normal skater stays default
until you spawn and enter the car.

Built on the engine-agnostic [rl_mechanics](https://github.com/chuggingbeans/rl-mechanics)
framework (real Rocket League mechanics ported from RocketSim). This repository holds only the
Skate 3 adapter, plugin pack and docs; the framework knows nothing about Skate 3.

> **Status (v0.1.0).** Plugin ABI v1 C ABI table, game state machine, spawning, instant
> enter/exit, 120 Hz car + ball physics against the map's own collision, real Octane/Dominus
> hitboxes, car–ball hits with Rocket League's extra hit impulse, Rocket League chase/ball camera
> (FOV, distance, height, angle, stiffness, swivel), HUD, 21-row Mods page settings (keybinds,
> deadzone, sensitivity, camera), hidden-run test scripts and the `.sce` pack build all work and
> have been run in Skate 3 CE (hidden University runs: spawn, enter, boost to 2300 uu/s, jump,
> exit; ball spawned, hit by the car at 905 uu/s; the host logs `21 settings` with the RL
> defaults). The car and ball are now **visible**: the CE host gained an appended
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
| `F` / `Enter` / pad `Triangle`/Y | enter the car when within 2.5 m of its hitbox (instant) |

**In the car** (Rocket League camera + HUD; defaults shown are the Rocket League layout;
`Classic (plugin)` keeps the old `Space` jump / `Shift` boost / `C` powerslide / `B` ball cam):
pad buttons are the same positions on every controller (PlayStation names first, Xbox in brackets:
`Cross/A`, `Circle/B`, `Square/X`, `Triangle/Y`, `L1/LB`, `R1/RB`, `L3/LS`, `R3/RS`, `Share/Back`),
so the defaults are Rocket League's PlayStation and Xbox defaults alike.

| Input (default) | Action |
|---|---|
| `W`/`S`, RT/LT | throttle / reverse |
| `A`/`D`, left stick X | steer on the ground; yaw left/right in the air |
| left stick Y (air) / `W`/`S` (air) | pitch (up = nose down) |
| `RMB` / pad `Cross`/A (`Space` in Classic) | jump (hold for height; in air = double jump / dodge) |
| `LMB` / pad `Circle`/B (`Shift` in Classic) | boost |
| `Left Shift` / pad `Square`/X (`C`/`Ctrl` in Classic) | powerslide on the ground; free air roll with steer in the air |
| `Q` / `E` / pad air-roll binds | directional air roll left / right (mod page rows Air Roll Left/Right (Pad), default Unbound like RL): full roll rate while held, stick still pitches/yaws |
| right stick X | camera swivel around the car (springs back when released) |
| `Space` / pad `Triangle`/Y (`B` in Classic) | toggle ball cam |
| `F6` / D-pad Down | reset the ball 2.6 m ahead of the car |
| `F8` / D-pad Up | recover: drop the car upright on the ground below |
| `F` / `Enter` / pad `Share`/Back (View) | leave the car; skater is put on foot beside it; the car parks |

**Mod page settings** (Game Settings > Mods > Rocket League Mechanics, 22 rows; Rocket League
defaults in **bold**): Car (**Octane**/Dominus); Start Boost (**100**/33); Jump/Boost/Powerslide/Ball
Cam (Pad) (**Cross/A**, **Circle/B**, **Square/X**, **Triangle/Y**); Air Roll Left/Right (Pad)
(**Unbound**); Exit Car (Pad) (**Share/Back**); Keyboard (**Rocket League**/Classic (plugin)); Controller Deadzone (**0.20**);
Dodge Deadzone (**0.80**); Steering/Aerial Sensitivity (**1.0**); Ball Cam (**On**/Off); Camera FOV
(**90**), Distance (**270** uu), Height (**100** uu), Angle (**-3** deg), Stiffness (**0.5**),
Swivel Speed (**2.5**).

## What it does

* **Any map, terrain-aware:** the car's ground probe, landing rays, sliding hitbox sweep and the
  ball's sphere sweep all go through `host->sweep` (the game's own collision), so ground, walls,
  props and custom maps work without any map data. The ground probe starts 30 uu (30 cm) above the
  car and reaches 25 uu below it, so kerbs / low lips (up to ~25 cm) are climbed, downhills keep
  the wheels planted and bigger drops go airborne; on slopes the car body pitches/rolls with the
  terrain normal and gravity pulls along the slope. Landings start their probe slightly above the
  previous position, so a car never falls through the map at a seam or after a missed probe.
* **Real hitboxes:** Octane `118.007 × 84.1994 × 36.1591` uu (centre `13.8757` forward, `20.755`
  up, wheels `12.5`/`15.0`) and Dominus `127.927 × 83.2799 × 31.3` (centre `9.0` forward, `15.75`
  up, wheels `12.0`/`13.5`) — RocketSim `CarConfig` minus Bullet's 2.5 uu margin, matching public
  RL hitbox tables. The box stops the car against walls/props (8 corner sweeps) and is the shape
  the ball hits (`collide_car_ball` in the framework: mass 180:30, RocketSim `Ball::_OnHit`
  extra hit impulse).
* **Driving:** full `rl_mechanics` car model at 120 Hz — throttle/brake/steer curves, handbrake,
  boost, jump, double jump, dodge (flip), flip-cancel, air control, gravity, speed/spin caps —
  evaluated in the ground's tangent plane on slopes, so uphill is slower, downhill faster and a
  jump pushes off along the slope normal.
* **Walls and kerbs:** walls, props and ceilings are swept with the hitbox corners (`26 uu` above
  the car while driving, so kerbs/stairs below that are climbed rather than blocking). Hitting a
  wall at an angle slides along it and turns the nose toward the wall, keeping your speed.
* **Ball:** full ball model (drag, bounce restitution/friction, spin-curved bounces, caps) and it
  keeps rolling on the map while you are back on the skater.
* **Enter/exit:** the skater is untouched in skater mode; entering takes over the view/camera and
  hides the skater (game `possess`, no animation); exiting puts the skater on free ground beside
  the car (probed with the host sweep), parks the car and hands the view back.
* **Camera & HUD:** Rocket League chase/ball camera from the interpolated car pose (eye = anchor +
  height up − heading × distance). The camera heading swings behind the car (or the car→ball line
  in ball cam) with the **Stiffness** row (0 = loose, 1 = locked), holds steady while the car is
  vertical, and ball cam transitions swing instead of snapping; the vertical follow eases through
  landings and kerb step-ups; the car mesh eases its rotation on landing instead of popping.
  Horizontal FOV converted to vertical for the host; right-stick swivel about the car. HUD shows car
  name, speed in uu/s and m/s, boost % and `SUPERSONIC`.
* **Air roll:** both kinds — **directional** (Air Roll Left/Right rows in the mod settings, default
  Unbound like RL, also Q/E): constant full-rate roll while held, stick keeps pitch and yaw
  (tornado); and **free** (powerslide + stick in the air): stick right rolls right, no yaw corkscrew.

## Verified in Skate 3 CE

Hidden runs with screenshots: the parked Octane beside the skater, the Octane in the new RL chase
camera while driving (HUD: `Octane 2300 uu/s (23.0 m/s) Boost 0% SUPERSONIC`; FOV 90 horizontal
-> 58.7 vertical), and the ball (RL ball diameter 1.825 m vs car length 1.18 m) with its texture;
`SKATE3_PLUGIN_TEST=drive` shows the car bottom-centre, `=ball` shows ball cam with the ball
centred and the car at the bottom. The host now logs `27 settings` and calls `set_setting` for
every row with the RL defaults above (incl. Game Mode, Infinite Boost, and Free Play reset
Ball/Car/All). Hidden test aid unchanged:
`SKATE3_PLUGIN_TEST="drive|ball|spawn"`.

## Not there yet
* **Visuals (arena + car)** - the CE host's appended `draw_mesh` hook draws the arena, boost pads,
  boost flames, car body + wheels (Octane / Dominus `.s3mesh` + embedded PNG textures) and ball
  every frame, in both skater and car modes; nothing is drawn while the mod is disabled. Assets are
  generated by `crates/rl_mechanics_skate3/tools/make_arena_meshes.py` and
  `glb_split_car.py`, then packed from a local `--assets-dir` (third-party assets are not in this
  repo). Fork exe (draw_mesh + sound_* + draw_rect/draw_text hooks) installed at `D:\RocketLeagueFork`.
* No skater-on-foot prompt text while near the car (ABI v1 only draws HUD while possessing).
* Car audio is wired through the host's appended sound_* hooks: looping engine (volume/pitch follow speed and throttle/boost) and boost loops, plus one-shot jump, land, ball hit, wall hit, boost-pad pickup, goal (Match only), flip reset and supersonic sounds; old hosts without the hooks stay silent.
* Car–world hits cancel velocity into the surface and slide along it (no wall bounce/tumble); no
  wall-riding or landing on steep cliff faces.
* Car–ball friction/spin and car rotation from hits are not modelled (framework side).
* No car–skater or car–car collision; the skater's own movement stays Skate 3's.


## Repository layout

```
crates/rl_mechanics_skate3/          Rust cdylib + rlib (the plugin)
  src/abi.rs                         Skate 3 CE plugin ABI v1 structs + exported s3_plugin_api + callbacks (draw_mesh appended)
  src/host.rs                        Host trait over host->sweep/log, WorldAdapter (core CollisionWorld); Host::draw_mesh
  src/game.rs                        state machine: skater/car modes, spawning, enter/exit, ticks, camera, HUD, submit_draws()
  tests/plugin_tests.rs              55 integration tests + 5 unit tests = 60 (incl. draw hook + old 56-byte host compat + settings/camera/keybind + camera lag/landing/vertical/air-roll (directional + free) + coasting/kerb/wall-slide/void-recovery + Free Play/Match, infinite boost, resets, 2D HUD, flip-reset)
  pack/                              info.json, thumb.png, README.txt staged into RocketLeague.sce
  tools/build_pack.py                release build (static CRT) -> dist/RocketLeague.sce + optional --install; copies .s3mesh too
  tools/blender_export_s3mesh.py     Blender: export a game static mesh (.s3mesh) + embedded PNG textures
docs/SKATE3_PLUGIN.md                design, ABI notes, implementation status, testing, draw hook
```

## Build & test

```bash
cargo test -p rl_mechanics_skate3          # 5 unit + 55 integration tests = 60
python crates/rl_mechanics_skate3/tools/build_pack.py            # release DLL + dist/RocketLeague.sce
```

To build a smaller pack for sharing, add `--slim` (leaves the `.glb` sources and `models.json`
out; the game only reads the `.s3mesh` files) and run `tools/optimize_s3mesh.py` on the converted
`.s3mesh` files first (lossless PNG re-encode): about 9.2 MB instead of 20 MB. The plugin DLL is
unsigned here; the CE launcher accepts an unsigned plugin pack only with `SCE_ALLOW_UNSIGNED_PLUGINS=1`
(or the pack folder can be dropped into `gamedata\plugins\rocket-league` by hand).

The framework dependency is pinned by git revision in the root `Cargo.toml`.

### Hidden-run test aid

`SKATE3_PLUGIN_TEST="drive"` (spawn, enter, boost+jump+dodge, report, exit), `"ball"` (spawn car
+ ball, drive into the ball), `"spawn"` (enter/exit placement), `"keys"` (scripted keyboard drive
through the real `read_controls` path: W throttle, coast, W+D turn) or `"tour"` (11 s scripted
drive around the map: hill climb, right turn, downhill, left turn, brake) drives a hidden run with
no input and logs state every 0.5 s as `PLUGIN rocket-league: ...`. Add `trace` (e.g.
`SKATE3_PLUGIN_TEST="tour trace"`, or just `trace` in a normal launch) for a `trace` line every
0.25 s in the car: position, velocity, ground flag, body tilt (up.z), mapped controls and
wall-hull contact. Example:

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

## Rocket League arena mode

Set the World mod-page row to **Rocket League arena** (default) to drive in the built-in soccar
arena instead of a Skate 3 map: analytic SoccarArena collision, kickoff, boost pads, goals with
a 1.2 s reset, and wall driving via 	ry_stick_to_wall. Game Mode row (Free Play default /
Match): in Free Play the arena goal/score/kickoff-reset logic is disabled (ball may enter the
net and stays; pads still respawn); Match keeps goals/score/kickoff. Infinite Boost (On default)
keeps the car's boost at 100% every tick in Free Play (arena and map, in car). Free Play reset
controls: Reset Ball (pad default D-pad Down / F6), Reset Car (pad default D-pad Up / F8),
Reset All (pad default D-pad Right / R). Hidden test aid: add `arena` to SKATE3_PLUGIN_TEST for
Free Play arena, `match` for Match arena (e.g. `arena match drive`); omit both (or add `map`)
for Skate 3 map mode.
