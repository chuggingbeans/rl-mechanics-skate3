Rocket League Mechanics - Skate 3 Community Edition plugin
==========================================================

Pure-Rust plugin built on the engine-agnostic `rl_mechanics` framework (Rocket League physics
ported from RocketSim). The normal skater is untouched until you spawn the car or ball.

CONTROLS
--------
On foot (plugin watching, Skate 3 plays normally):
  F5 / D-pad Up            spawn (or move) the car 3.6 m ahead of you, on the ground
  F6 / D-pad Down          spawn / reset the ball 2.6 m ahead of you
  F7 / D-pad Left/Right    switch the car model: Octane <-> Dominus
  F / Enter / pad Y        enter the car when you are within 2.5 m of its hitbox (instant)

In the car (the plugin owns the camera and HUD):
  W / S, triggers, left stick Y      throttle / reverse (holding boost also counts as throttle)
  A / D, left stick X                steer
  Space / A                          jump (hold for a higher jump; in the air = double jump / dodge)
  Shift / X / RB                     boost
  C / Ctrl / B                       handbrake / powerslide
  Q / E / D-pad Left / Right         air roll left / right (handbrake + steer also free-rolls in the air)
  Arrow keys / right stick           pitch (up/down) and yaw (left/right) in the air
  F6 / D-pad Down                    reset the ball 2.6 m ahead of the car
  F8 / D-pad Up                      recover: drop the car upright on the ground below it
  F / Enter / pad Y                  leave the car; the skater is put on foot beside it

MOD SETTINGS (Game Settings > Mods > Rocket League Mechanics)
-------------------------------------------------------------
  Car           Octane / Dominus
  Start Boost   100 / 33 (Rocket League spawn boost)
  Chase Camera  Close / Normal / Far

CAR HITBOXES
------------
The cars collide with the real Rocket League hitboxes (RocketSim CarConfig / public RL hitbox
data), in unreal units (1 uu = 1 cm):
  Octane   118.007 x 84.1994 x 36.1591, centre 13.8757 forward, 20.755 up, wheels 12.5 / 15.0
  Dominus  127.927 x 83.2799 x 31.3,    centre  9.0    forward, 15.75  up, wheels 12.0 / 13.5
  Ball     radius 91.25
The hitbox is used for map collision (corner sweeps against the game's own world collision, so it
works on any map) and for ball contacts (mass 180:30, RocketSim's car-ball extra hit impulse).

VISUALS
-------
The CE host's appended draw_mesh hook draws the car and ball (Octane / Dominus .s3mesh plus
embedded PNG textures) every frame, in both skater and car modes; nothing is drawn while the mod
is disabled. Model assets (converted from the user's FBX models, scaled to the hitboxes above:
Octane 6980 tris / 6 materials / 4 textures, Dominus 6778 tris / 7 materials / 4 textures,
Ball 1766 tris / 2 materials / 1 texture) live in mod/models/ when the pack is built with
--assets-dir.

DEVELOPMENT / TESTING
---------------------
SKATE3_PLUGIN_TEST="drive" | "ball" | "spawn" drives a hidden run without input and logs state
every 0.5 s (PLUGIN rocket-league: ...). Build the pack with
  python crates/rl_mechanics_skate3/tools/build_pack.py --install <game>/gamedata/plugins
Unsigned dev packs load when the folder is put in the game's plugins folder (the launcher imports
only signed packs; a folder placed there by hand is left alone).
