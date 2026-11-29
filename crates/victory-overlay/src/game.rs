//! The trainer's game side: runs on the game thread inside ScriptHook VI's
//! tick ([`crate::shvi`]). Takes the overlay's queued commands, holds the
//! toggles that are on (the game's scripts set the same states, so a toggle
//! is set again every frame or every half second), and reads what the
//! overlay shows (position, health, wanted level, clock).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::rows::Outcome;
use crate::shvi::{A, Ent, Natives};

struct Cmd {
    id: &'static str,
    value: f32,
    text: Option<String>,
}

static CMDS: Mutex<Vec<Cmd>> = Mutex::new(Vec::new());
static RESULTS: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());
static READ: Mutex<Option<Readout>> = Mutex::new(None);

/// What the overlay shows of the game.
#[derive(Clone, Debug, Default)]
pub(crate) struct Readout {
    pub ped: bool,
    pub pos: [f32; 3],
    pub heading: f32,
    pub health: (i32, i32),
    pub wanted: i32,
    pub in_vehicle: bool,
    /// m/s, of the vehicle when in one.
    pub speed: f32,
    pub clock: (i32, i32),
}

/// Queues a command for the next tick.
pub(crate) fn queue(id: &'static str, value: f32, text: Option<String>) {
    let mut cmds = CMDS.lock().unwrap_or_else(|e| e.into_inner());
    if cmds.len() < 64 {
        cmds.push(Cmd { id, value, text });
    }
}

/// What the ticks since the last call did (for toasts).
pub(crate) fn take_results() -> Vec<Outcome> {
    std::mem::take(&mut *RESULTS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn readout() -> Readout {
    READ.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

fn say(o: Outcome) {
    let mut r = RESULTS.lock().unwrap_or_else(|e| e.into_inner());
    if r.len() < 32 {
        r.push(o);
    }
}

/// What the tick remembers between frames.
struct Mem {
    /// The toggles as last applied (for the one call that turns one off).
    applied: HashMap<&'static str, bool>,
    vals: HashMap<String, f32>,
    max_wanted: Option<i32>,
    slow: Instant,
    last: Instant,
    jump_down: bool,
    cam: Option<(i32, [f32; 3], [f32; 3])>,
    noclip: Option<[f32; 3]>,
}

static MEM: Mutex<Option<Mem>> = Mutex::new(None);

const NONE: Ent = [0, 0];

fn on(vals: &HashMap<String, f32>, id: &str) -> bool {
    vals.get(id).is_some_and(|v| *v != 0.0)
}

fn val(vals: &HashMap<String, f32>, id: &str, def: f32) -> f32 {
    vals.get(id).copied().unwrap_or(def)
}

/// Keys the tick reads itself (no-clip, the free camera, super jump):
/// only with our window in front and the overlay closed.
fn key(vk: u8) -> bool {
    if crate::SETTINGS_MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed) || !crate::input::focused() {
        return false;
    }
    crate::input::key_down(vk)
}

pub(crate) fn tick(n: &Natives) {
    let ped = n.ent("PLAYER_PED_ID", &[]);
    let mut guard = MEM.lock().unwrap_or_else(|e| e.into_inner());
    let mem = guard.get_or_insert_with(|| Mem {
        applied: HashMap::new(),
        vals: HashMap::new(),
        max_wanted: None,
        slow: Instant::now(),
        last: Instant::now(),
        jump_down: false,
        cam: None,
        noclip: None,
    });
    let dt = mem.last.elapsed().as_secs_f32().min(0.1);
    mem.last = Instant::now();
    if ped == NONE {
        *READ.lock().unwrap_or_else(|e| e.into_inner()) = Some(Readout::default());
        return;
    }
    if let Some(vals) = crate::trainer::try_values() {
        mem.vals = vals;
    }
    let vals = mem.vals.clone();
    let in_vehicle = n.boolean("IS_PED_IN_ANY_VEHICLE", &[A::E(ped), A::B(false), A::B(false), A::B(false)]);
    let veh = if in_vehicle { n.ent("GET_VEHICLE_PED_IS_USING", &[A::E(ped), A::B(false)]) } else { NONE };
    let target = if veh != NONE { veh } else { ped };
    let pos = n.vec3("GET_ENTITY_COORDS", &[A::E(target), A::B(true)]);
    {
        let read = Readout {
            ped: true,
            pos,
            heading: n.float("GET_ENTITY_HEADING", &[A::E(target)]),
            health: (n.int("GET_ENTITY_HEALTH", &[A::E(ped)]), n.int("GET_ENTITY_MAX_HEALTH", &[A::E(ped), A::B(false)])),
            wanted: n.int("GET_PLAYER_WANTED_LEVEL", &[A::E(ped)]),
            in_vehicle,
            speed: n.float("GET_ENTITY_SPEED", &[A::E(target)]),
            clock: (n.int("GET_CLOCK_HOURS", &[]), n.int("GET_CLOCK_MINUTES", &[])),
        };
        *READ.lock().unwrap_or_else(|e| e.into_inner()) = Some(read);
    }
    let cmds = std::mem::take(&mut *CMDS.lock().unwrap_or_else(|e| e.into_inner()));
    let g = Game { n, ped, veh, target, pos };
    for cmd in cmds {
        let out = g.command(mem, &vals, &cmd);
        if let Some(out) = out {
            say(out);
        }
    }
    g.holds(mem, &vals, dt);
}

struct Game<'a> {
    n: &'a Natives,
    ped: Ent,
    veh: Ent,
    target: Ent,
    pos: [f32; 3],
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

impl Game<'_> {
    fn move_to(&self, at: [f32; 3]) {
        self.n.void("SET_ENTITY_COORDS", &[A::E(self.target), A::V(at), A::B(false), A::B(false), A::B(false), A::B(false), A::F(-1.0)]);
    }

    fn need_vehicle(&self) -> Result<Ent, String> {
        if self.veh == NONE { Err("you are not in a vehicle".into()) } else { Ok(self.veh) }
    }

    fn weather(&self, i: usize) -> Option<(u32, &'static str)> {
        let name = *crate::trainer::WEATHERS.get(i)?;
        let hash = match name.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => crate::shvi::joaat(name),
        };
        Some((hash, name))
    }

    fn set_weather(&self, hash: u32) {
        // (hash, 1, 1, 0, 0 s, 0, 1): the form the game's scripts use most (ScriptHook VI's notes).
        self.n.void("SET_WEATHER_TYPE", &[A::U(hash), A::B(true), A::B(true), A::B(false), A::F(0.0), A::B(false), A::B(true)]);
    }

    /// One queued command; what it did.
    fn command(&self, mem: &mut Mem, vals: &HashMap<String, f32>, cmd: &Cmd) -> Option<Outcome> {
        let n = self.n;
        let (ped, v) = (self.ped, cmd.value);
        let on = v != 0.0;
        let onoff = |label: &str| Ok(format!("{label} {}", if on { "ON" } else { "OFF" }));
        Some(match cmd.id {
            // Toggles: the hold applies them; said here.
            "player.god" => onoff("God mode"),
            "player.stamina" => onoff("Infinite stamina"),
            "player.neverwanted" => onoff("Never wanted"),
            "player.ammo" => onoff("Infinite ammo"),
            "player.superrun" => onoff("Super run"),
            "player.superjump" => onoff("Super jump"),
            "player.invisible" => onoff("Invisible"),
            "player.noragdoll" => onoff("No ragdoll"),
            "player.ignored" => onoff("Everyone ignores you:"),
            "player.police" => onoff("Police ignore you:"),
            "player.breath" => onoff("Unlimited breath"),
            "player.freeze" => onoff("Frozen:"),
            "veh.god" => onoff("Indestructible vehicle"),
            "veh.autorepair" => onoff("Auto repair"),
            "veh.nogravity" => onoff("Vehicle gravity off:"),
            "world.freezetime" => onoff("Time frozen:"),
            "world.weatherhold" => onoff("Weather held:"),
            "world.nocops" => onoff("No random police:"),
            "world.gamepause" => onoff("Game paused:"),
            "tp.noclip" => onoff("No-clip"),
            "cam.free" => onoff("Free camera"),
            "player.heal" => {
                let max = n.int("GET_ENTITY_MAX_HEALTH", &[A::E(ped), A::B(false)]);
                n.void("SET_ENTITY_HEALTH", &[A::E(ped), A::I(max), A::E(NONE), A::B(false), A::B(false)]);
                Ok(format!("Healed to {max}"))
            }
            "player.vitals" => {
                for i in 0..6 {
                    let max = n.float("VI_GET_PED_VITAL_MAX", &[A::E(ped), A::I(i)]);
                    if max > 0.0 {
                        n.void("VI_SET_PED_VITAL", &[A::E(ped), A::F(max), A::I(i)]);
                    }
                }
                Ok("Armour and vitals refilled".into())
            }
            "player.maxhealth" => {
                n.void("SET_PED_MAX_HEALTH", &[A::E(ped), A::I(v as i32)]);
                n.void("SET_ENTITY_HEALTH", &[A::E(ped), A::I(v as i32), A::E(NONE), A::B(false), A::B(false)]);
                Ok(format!("Max health {}", v as i32))
            }
            "player.regen" => {
                let me = n.int("GET_PLAYER_INDEX", &[]);
                n.void("SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER", &[A::I(me), A::F(v)]);
                Ok(format!("Health recharge {v:.0}x"))
            }
            "player.clearwanted" => {
                n.void("CLEAR_PLAYER_WANTED_LEVEL", &[A::E(ped)]);
                Ok("Wanted level cleared".into())
            }
            "player.wanted" => {
                n.void("CLEAR_PLAYER_WANTED_LEVEL", &[A::E(ped)]);
                if v >= 1.0 {
                    n.void("VI_RAISE_PLAYER_WANTED_LEVEL", &[A::E(ped), A::I(v as i32)]);
                }
                Ok(format!("Wanted level set to {} (now reads {})", v as i32, n.int("GET_PLAYER_WANTED_LEVEL", &[A::E(ped)])))
            }
            "player.launch" => {
                n.void("SET_ENTITY_VELOCITY", &[A::E(self.target), A::V([0.0, 0.0, 30.0])]);
                Ok("Launched".into())
            }
            "veh.repair" => self.need_vehicle().map(|veh| {
                n.void("SET_VEHICLE_FIXED", &[A::E(veh)]);
                "Vehicle repaired".into()
            }),
            "veh.boost" => self.need_vehicle().map(|veh| {
                let speed = n.float("GET_ENTITY_SPEED", &[A::E(veh)]) + val(vals, "veh.boostamount", 25.0);
                n.void("SET_VEHICLE_FORWARD_SPEED", &[A::E(veh), A::F(speed), A::B(false)]);
                format!("Boost to {:.0} km/h", speed * 3.6)
            }),
            "veh.stop" => self.need_vehicle().map(|veh| {
                n.void("SET_VEHICLE_FORWARD_SPEED", &[A::E(veh), A::F(0.0), A::B(false)]);
                "Stopped".into()
            }),
            "veh.flip" => self.need_vehicle().map(|veh| {
                n.void("SET_VEHICLE_ON_GROUND_PROPERLY", &[A::E(veh), A::B(false), A::I(0), A::B(false)]);
                "Flipped upright".into()
            }),
            "veh.engine" => self.need_vehicle().map(|veh| {
                n.void("SET_VEHICLE_ENGINE_ON", &[A::E(veh), A::B(true), A::B(true), A::B(false)]);
                "Engine on".into()
            }),
            "veh.delete" => self.need_vehicle().map(|veh| {
                n.void("SET_ENTITY_AS_MISSION_ENTITY", &[A::E(veh), A::B(true), A::B(true)]);
                let held = veh;
                // It takes the address of the script's reference (and clears it).
                n.void("DELETE_VEHICLE", &[A::P((&raw const held).cast())]);
                "Vehicle deleted (if the game let go of it)".into()
            }),
            "world.hour" | "world.minute" => {
                let (h, m) = if cmd.id == "world.hour" {
                    (v as i32, n.int("GET_CLOCK_MINUTES", &[]))
                } else {
                    (n.int("GET_CLOCK_HOURS", &[]), v as i32)
                };
                n.void("SET_CLOCK_TIME", &[A::I(h), A::I(m), A::I(0), A::B(false)]);
                Ok(format!("Clock set to {h:02}:{m:02}"))
            }
            "world.weather" => match self.weather(v as usize) {
                Some((hash, name)) => {
                    self.set_weather(hash);
                    Ok(format!("Weather: {name}"))
                }
                None => Err("no such weather".into()),
            },
            "world.weatherrandom" => {
                n.void("SET_RANDOM_WEATHER_TYPE", &[A::B(false), A::B(false)]);
                Ok("Random weather".into())
            }
            "world.weatherclear" => {
                n.void("CLEAR_OVERRIDE_WEATHER", &[]);
                n.void("CLEAR_WEATHER_TYPE_PERSIST", &[]);
                Ok("The game's own weather again".into())
            }
            "world.rain" => {
                n.void("SET_RAIN", &[A::F(v)]);
                Ok(format!("Rain {v:.1}"))
            }
            "world.wind" => {
                n.void("SET_WIND_SPEED", &[A::F(v)]);
                Ok(format!("Wind {v:.1} m/s"))
            }
            "world.gravity" => {
                n.void("SET_GRAVITY_LEVEL", &[A::I(v as i32)]);
                Ok(format!("Gravity: {}", crate::trainer::GRAVITY.get(v as usize).unwrap_or(&"?")))
            }
            "world.fires" => {
                n.void("STOP_FIRE_IN_RANGE", &[A::V(self.pos), A::F(50.0)]);
                Ok("Fires within 50 m put out".into())
            }
            "tp.waypoint" => {
                if !n.boolean("IS_WAYPOINT_ACTIVE", &[]) {
                    Err("no waypoint set: put one on the map first".into())
                } else {
                    let w = n.vec3("_GET_WAYPOINT_COORDS", &[]);
                    let z = if w[2] != 0.0 { w[2] } else { self.pos[2] };
                    self.move_to([w[0], w[1], z]);
                    Ok(format!("At the waypoint ({:.0}, {:.0}, {:.0}){}", w[0], w[1], z, if w[2] == 0.0 { ", your height kept" } else { "" }))
                }
            }
            "tp.save" => {
                let heading = n.float("GET_ENTITY_HEADING", &[A::E(self.target)]);
                let name = crate::trainer::with_store(|s| {
                    let name = format!("Place {}", s.spots.len() + 1);
                    s.spots.push(crate::trainer::Spot { name: name.clone(), at: self.pos, heading });
                    crate::trainer::with_store_touch(s);
                    name
                });
                Ok(format!("Saved {name} ({:.0}, {:.0}, {:.0})", self.pos[0], self.pos[1], self.pos[2]))
            }
            "tp.spot" => {
                let text = cmd.text.clone().unwrap_or_default();
                let (nums, name) = text.split_once('|').unwrap_or((&text, ""));
                let p: Vec<f32> = nums.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                if let [x, y, z, h] = p[..] {
                    self.move_to([x, y, z]);
                    n.void("SET_ENTITY_HEADING", &[A::E(self.target), A::F(h)]);
                    Ok(format!("At {name}"))
                } else {
                    Err("that place is unreadable".into())
                }
            }
            "tp.coords" => {
                let text = cmd.text.clone().unwrap_or_default();
                let p: Vec<f32> = text.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|x| x.trim().parse().ok()).collect();
                match p[..] {
                    [x, y, z] => {
                        self.move_to([x, y, z]);
                        Ok(format!("At {x:.0}, {y:.0}, {z:.0}"))
                    }
                    [x, y] => {
                        self.move_to([x, y, self.pos[2]]);
                        Ok(format!("At {x:.0}, {y:.0} (your height kept)"))
                    }
                    _ => Err(format!("'{text}' is not x y z")),
                }
            }
            "tp.forward" | "tp.up" | "tp.down" => {
                let step = val(vals, "tp.step", 5.0);
                let to = match cmd.id {
                    "tp.forward" => add(self.pos, n.vec3("GET_ENTITY_FORWARD_VECTOR", &[A::E(self.target)]), step),
                    "tp.up" => add(self.pos, [0.0, 0.0, 1.0], step),
                    _ => add(self.pos, [0.0, 0.0, -1.0], step),
                };
                self.move_to(to);
                Ok(format!("Moved {step:.0} m"))
            }
            "cam.fov" => match mem.cam {
                Some((cam, ..)) => {
                    n.void("SET_CAM_FOV", &[A::I(cam), A::F(v)]);
                    Ok(format!("Field of view {v:.0}"))
                }
                None => Ok(format!("Field of view {v:.0} (for the free camera)")),
            },
            "cam.shake" => {
                n.void("STOP_GAMEPLAY_CAM_SHAKING", &[A::B(true)]);
                Ok("Camera shake stopped".into())
            }
            other => Err(format!("{other}: not known to the game side")),
        })
    }

    /// The toggles that are on, applied again; those just turned off, once.
    fn holds(&self, mem: &mut Mem, vals: &HashMap<String, f32>, dt: f32) {
        let n = self.n;
        let ped = self.ped;
        let slow = mem.slow.elapsed() >= Duration::from_millis(500);
        if slow {
            mem.slow = Instant::now();
        }
        macro_rules! edge {
            ($id:expr) => {{
                let now = on(vals, $id);
                let was = mem.applied.insert($id, now).unwrap_or(false);
                (now, was && !now)
            }};
        }
        // Every frame while on, once when turned off.
        for (id, name) in [
            ("player.god", "SET_ENTITY_INVINCIBLE"),
            ("player.ammo", "SET_PED_INFINITE_AMMO_CLIP"),
            ("player.ignored", "SET_EVERYONE_IGNORE_PLAYER"),
            ("player.police", "SET_POLICE_IGNORE_PLAYER"),
            ("player.freeze", "FREEZE_ENTITY_POSITION"),
        ] {
            let (now, off) = edge!(id);
            if now || off {
                n.void(name, &[A::E(ped), A::B(now)]);
            }
        }
        for (id, name) in [("player.invisible", "SET_ENTITY_VISIBLE"), ("player.noragdoll", "SET_PED_CAN_RAGDOLL")] {
            let (now, off) = edge!(id);
            if now || off {
                n.void(name, &[A::E(ped), A::B(!now)]);
            }
        }
        let (now, off) = edge!("player.breath");
        if (now && slow) || off {
            n.void("SET_PED_MAX_TIME_UNDERWATER", &[A::E(ped), A::F(if now { 1.0e6 } else { 30.0 })]);
        }
        let (now, _) = edge!("player.stamina");
        if now && slow {
            let max = n.float("_GET_PED_MAX_STAMINA", &[A::E(ped)]);
            n.void("_RESTORE_PED_STAMINA", &[A::E(ped), A::F(if max > 0.0 { max } else { 100.0 })]);
        }
        let (now, off) = edge!("player.neverwanted");
        if now {
            if mem.max_wanted.is_none() {
                mem.max_wanted = Some(n.int("GET_MAX_WANTED_LEVEL", &[]));
            }
            n.void("CLEAR_PLAYER_WANTED_LEVEL", &[A::E(ped)]);
            n.void("SET_MAX_WANTED_LEVEL", &[A::I(0)]);
        } else if off {
            let max = mem.max_wanted.take().filter(|m| *m > 0).unwrap_or(5);
            n.void("SET_MAX_WANTED_LEVEL", &[A::I(max)]);
        }
        let (now, off) = edge!("player.superrun");
        if now || off {
            n.void("SET_PED_MOVE_RATE_OVERRIDE", &[A::E(ped), A::F(if now { val(vals, "player.runspeed", 1.5) } else { 1.0 })]);
        }
        let (now, _) = edge!("player.superjump");
        let jump = key(0x20) || crate::input::pad_button(0x4000);
        if now && jump && !mem.jump_down && n.boolean("IS_PED_ON_FOOT", &[A::E(ped)]) {
            let fwd = n.vec3("GET_ENTITY_FORWARD_VECTOR", &[A::E(ped)]);
            let speed = n.float("GET_ENTITY_SPEED", &[A::E(ped)]).max(4.0);
            n.void("SET_ENTITY_VELOCITY", &[A::E(ped), A::V([fwd[0] * speed, fwd[1] * speed, val(vals, "player.jumpheight", 14.0)])]);
        }
        mem.jump_down = jump;
        // The vehicle's.
        if self.veh != NONE {
            let veh = self.veh;
            let (now, off) = edge!("veh.god");
            if now || off {
                n.void("SET_ENTITY_INVINCIBLE", &[A::E(veh), A::B(now)]);
                n.void("SET_VEHICLE_STRONG", &[A::E(veh), A::B(now)]);
                n.void("SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED", &[A::E(veh), A::B(!now)]);
            }
            let (now, _) = edge!("veh.autorepair");
            if now && slow && n.float("GET_VEHICLE_BODY_HEALTH", &[A::E(veh)]) < 999.0 {
                n.void("SET_VEHICLE_FIXED", &[A::E(veh)]);
            }
            let (now, off) = edge!("veh.nogravity");
            if now || off {
                n.void("SET_VEHICLE_GRAVITY", &[A::E(veh), A::B(!now)]);
            }
            let power = val(vals, "veh.power", 1.0);
            if power > 1.0 {
                n.void("SET_VEHICLE_CHEAT_POWER_INCREASE", &[A::E(veh), A::F(power)]);
            }
        }
        // The world's.
        let (now, off) = edge!("world.freezetime");
        if (now && slow) || off {
            n.void("PAUSE_CLOCK", &[A::B(now), A::B(false)]);
        }
        let (now, _) = edge!("world.weatherhold");
        if now && slow
            && let Some((hash, _)) = self.weather(val(vals, "world.weather", 0.0) as usize)
        {
            self.set_weather(hash);
        }
        let (now, off) = edge!("world.nocops");
        if (now && slow) || off {
            n.void("SET_CREATE_RANDOM_COPS", &[A::B(!now)]);
        }
        // Once each way: a held pause would fight the game's own menu.
        let now = on(vals, "world.gamepause");
        if mem.applied.insert("world.gamepause", now).unwrap_or(false) != now {
            n.void("SET_GAME_PAUSED", &[A::B(now)]);
        }
        let traffic = val(vals, "world.traffic", 1.0);
        if (traffic - 1.0).abs() > 0.01 {
            for name in ["SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME"] {
                n.void(name, &[A::F(traffic)]);
            }
        }
        let peds = val(vals, "world.peds", 1.0);
        if (peds - 1.0).abs() > 0.01 {
            n.void("SET_PED_DENSITY_MULTIPLIER_THIS_FRAME", &[A::F(peds)]);
            n.void("SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME", &[A::F(peds)]);
        }
        let scale = val(vals, "world.timescale", 1.0);
        let was_slow = mem.applied.insert("world.timescale.on", scale < 0.99).unwrap_or(false);
        if scale < 0.99 || was_slow {
            n.void("SET_TIME_SCALE", &[A::F(scale.clamp(0.0, 1.0))]);
        }
        // No-clip: the target frozen and moved along the camera.
        let (now, off) = edge!("tp.noclip");
        if now {
            let at = *mem.noclip.get_or_insert(self.pos);
            n.void("FREEZE_ENTITY_POSITION", &[A::E(self.target), A::B(true)]);
            let rot = n.vec3("GET_GAMEPLAY_CAM_ROT", &[A::I(2)]);
            let (pitch, yaw) = (rot[0].to_radians(), rot[2].to_radians());
            let fwd = [-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin()];
            let right = [yaw.cos(), yaw.sin(), 0.0];
            let speed = val(vals, "tp.noclipspeed", 10.0) * if key(0x10) { 4.0 } else { 1.0 } * dt;
            let mut to = at;
            for (vk, dir, k) in [(b'W', fwd, 1.0), (b'S', fwd, -1.0), (b'D', right, 1.0), (b'A', right, -1.0), (0x20, [0.0, 0.0, 1.0], 1.0), (0x11, [0.0, 0.0, 1.0], -1.0)] {
                if key(vk) {
                    to = add(to, dir, k * speed);
                }
            }
            if to != at {
                self.move_to(to);
            }
            mem.noclip = Some(to);
        } else {
            mem.noclip = None;
            if off {
                n.void("FREEZE_ENTITY_POSITION", &[A::E(self.target), A::B(false)]);
            }
        }
        // The free camera.
        let (now, off) = edge!("cam.free");
        if now {
            let (cam, mut at, mut rot) = match mem.cam {
                Some(c) => c,
                None => {
                    let at = n.vec3("GET_GAMEPLAY_CAM_COORD", &[]);
                    let rot = n.vec3("GET_GAMEPLAY_CAM_ROT", &[A::I(2)]);
                    let fov = val(vals, "cam.fov", 50.0);
                    let cam = n.int(
                        "CREATE_CAMERA_WITH_PARAMS",
                        &[A::U(crate::shvi::joaat("DEFAULT_SCRIPTED_CAMERA")), A::V(at), A::V(rot), A::F(fov), A::B(false), A::I(2)],
                    );
                    n.void("SET_CAM_ACTIVE", &[A::I(cam), A::B(true)]);
                    n.void("RENDER_SCRIPT_CAMS", &[A::B(true), A::B(false), A::I(0), A::B(true), A::B(false), A::I(0)]);
                    (cam, at, rot)
                }
            };
            n.void("FREEZE_ENTITY_POSITION", &[A::E(ped), A::B(true)]);
            let look = 70.0 * dt;
            for (vk, axis, k) in [(0x26u8, 0, 1.0), (0x28, 0, -1.0), (0x25, 2, 1.0), (0x27, 2, -1.0)] {
                if key(vk) {
                    rot[axis] += k * look;
                }
            }
            rot[0] = rot[0].clamp(-89.0, 89.0);
            let (pitch, yaw) = (rot[0].to_radians(), rot[2].to_radians());
            let fwd = [-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin()];
            let right = [yaw.cos(), yaw.sin(), 0.0];
            let speed = val(vals, "cam.speed", 10.0) * if key(0x10) { 4.0 } else { 1.0 } * dt;
            for (vk, dir, k) in [(b'W', fwd, 1.0), (b'S', fwd, -1.0), (b'D', right, 1.0), (b'A', right, -1.0), (0x20, [0.0, 0.0, 1.0], 1.0), (0x11, [0.0, 0.0, 1.0], -1.0)] {
                if key(vk) {
                    at = add(at, dir, k * speed);
                }
            }
            n.void("SET_CAM_COORD", &[A::I(cam), A::V(at), A::B(false)]);
            n.void("SET_CAM_ROT", &[A::I(cam), A::V(rot), A::I(2), A::B(false)]);
            mem.cam = Some((cam, at, rot));
        } else if off || mem.cam.is_some() {
            if let Some((cam, ..)) = mem.cam.take() {
                n.void("RENDER_SCRIPT_CAMS", &[A::B(false), A::B(false), A::I(0), A::B(true), A::B(false), A::I(0)]);
                n.void("SET_CAM_ACTIVE", &[A::I(cam), A::B(false)]);
                n.void("DESTROY_CAM", &[A::I(cam), A::B(false)]);
            }
            n.void("FREEZE_ENTITY_POSITION", &[A::E(ped), A::B(on(vals, "player.freeze"))]);
        }
    }
}
