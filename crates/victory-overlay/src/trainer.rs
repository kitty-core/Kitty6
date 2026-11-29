//! The trainer (F4): what it offers, the values the player set, and what an
//! act on a row does. Game features are run by [`crate::game`] on the game
//! thread through ScriptHook VI; layer features (cutscene skip, pause, frame
//! cap, panel, mods, log) run here at once.
//!
//! Which natives a feature calls and how is taken from ScriptHook VI's
//! NativeDB (modpapi/scripthook-vi, `nativedb/db/1794606036`, CC BY 4.0) and
//! its trainer's notes on what was seen in game (`docs/TRAINER.md`); the
//! code is ours. A feature whose native names are only guessed there is
//! marked experimental, and one that is known not to work is listed with
//! the reason instead of being left out.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::rows::{Act, Avail, Outcome, Row, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cat {
    Fav,
    Player,
    Vehicle,
    Spawn,
    World,
    Teleport,
    Camera,
    Cutscene,
    Session,
    Overlay,
}

impl Cat {
    pub(crate) const ALL: [Cat; 10] =
        [Cat::Fav, Cat::Player, Cat::Vehicle, Cat::Spawn, Cat::World, Cat::Teleport, Cat::Camera, Cat::Cutscene, Cat::Session, Cat::Overlay];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Cat::Fav => "Favourites",
            Cat::Player => "Player",
            Cat::Vehicle => "Vehicle",
            Cat::Spawn => "Spawn",
            Cat::World => "World",
            Cat::Teleport => "Teleport",
            Cat::Camera => "Camera",
            Cat::Cutscene => "Cutscenes",
            Cat::Session => "Session",
            Cat::Overlay => "Overlay",
        }
    }
}

/// How a number is shown.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fmt {
    Int,
    F1,
    Mul,
    Hour,
    Minute,
    Secs,
    Metres,
    Speed,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Toggle,
    Action(&'static str),
    /// `apply`: a change is sent to the game at once.
    Num { min: f32, max: f32, step: f32, def: f32, fmt: Fmt, apply: bool },
    Choice { opts: &'static [&'static str], def: usize, apply: bool },
    /// Typed text, sent on Enter.
    Edit,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Needs {
    /// The layer does it.
    Layer,
    /// Natives through ScriptHook VI.
    Game(&'static [&'static str]),
    /// Not possible yet: why.
    Never(&'static str),
}

#[derive(Clone, Debug)]
pub(crate) struct Feat {
    pub id: &'static str,
    pub cat: Cat,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub needs: Needs,
    /// Experimental: why.
    pub exp: Option<&'static str>,
}

const GUIDE: &str = "rests on native names ScriptHook VI's NativeDB only guesses";

/// Weather the title's scripts ask for: named where a name hashes to the
/// hash they pass, else by hash (ScriptHook VI's trainer data).
pub(crate) const WEATHERS: &[&str] =
    &["SUNNY", "OVERCAST", "FOG", "THUNDERSTORM", "HURRICANE", "0xCF3A0F21", "0x57F53C65", "0x6563BA05", "0xF1444588", "0x9033FF87", "0x5EBC0DF0"];
pub(crate) const GRAVITY: &[&str] = &["Normal", "Low", "Very low", "None"];
pub(crate) const WANTED: &[&str] = &["0", "1", "2", "3", "4", "5"];
pub(crate) const CAPS: &[&str] = &["Off", "60", "30", "20", "15", "10", "5"];
pub(crate) const SKIP_KEYS: &[&str] = &["Space", "Enter", "Back", "Esc"];
pub(crate) const SCALES: &[&str] = &["80%", "90%", "100%", "115%", "130%", "150%"];

fn f(id: &'static str, cat: Cat, label: &'static str, kind: Kind, needs: Needs, help: &'static str) -> Feat {
    Feat { id, cat, label, help, kind, needs, exp: None }
}

fn num(min: f32, max: f32, step: f32, def: f32, fmt: Fmt, apply: bool) -> Kind {
    Kind::Num { min, max, step, def, fmt, apply }
}

fn choice(opts: &'static [&'static str], def: usize, apply: bool) -> Kind {
    Kind::Choice { opts, def, apply }
}

const IN_VEHICLE: &[&str] = &["IS_PED_IN_ANY_VEHICLE", "GET_VEHICLE_PED_IS_USING"];

/// Every feature, in the order they are listed.
#[rustfmt::skip]
pub(crate) fn catalogue() -> Vec<Feat> {
    use Cat::*;
    use Kind::{Action, Edit, Toggle};
    use Needs::{Game, Layer, Never};
    let mut v = vec![
        // ------------------------------------------------------------ player
        f("player.god", Player, "God mode", Toggle, Game(&["SET_ENTITY_INVINCIBLE"]), "Nothing hurts you. Held every frame, as the game's scripts set it too."),
        f("player.heal", Player, "Heal", Action("Heal"), Game(&["SET_ENTITY_HEALTH", "GET_ENTITY_MAX_HEALTH"]), "Health back to full."),
        f("player.vitals", Player, "Refill armour and vitals", Action("Refill"), Game(&["VI_SET_PED_VITAL", "VI_GET_PED_VITAL_MAX"]), "All six vitals (health, armour and the rest) to their maximum, as the game's own restore does."),
        f("player.maxhealth", Player, "Max health", num(100.0, 1000.0, 50.0, 200.0, Fmt::Int, true), Game(&["SET_PED_MAX_HEALTH", "SET_ENTITY_HEALTH"]), "Sets the maximum and fills it."),
        f("player.regen", Player, "Health recharge", num(1.0, 20.0, 1.0, 1.0, Fmt::Mul, true), Game(&["SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER", "GET_PLAYER_INDEX"]), "How fast health comes back by itself."),
        Feat { exp: Some(GUIDE), ..f("player.stamina", Player, "Infinite stamina", Toggle, Game(&["_RESTORE_PED_STAMINA", "_GET_PED_MAX_STAMINA"]), "Stamina refilled twice a second.") },
        f("player.neverwanted", Player, "Never wanted", Toggle, Game(&["CLEAR_PLAYER_WANTED_LEVEL", "SET_MAX_WANTED_LEVEL", "GET_MAX_WANTED_LEVEL"]), "No wanted level: cleared every frame, maximum set to 0 (put back when off)."),
        f("player.clearwanted", Player, "Clear wanted level", Action("Clear"), Game(&["CLEAR_PLAYER_WANTED_LEVEL"]), "Once."),
        Feat { exp: Some("raising showed no effect in ScriptHook VI's tests during the intro"), ..f("player.wanted", Player, "Set wanted level", choice(WANTED, 0, true), Game(&["CLEAR_PLAYER_WANTED_LEVEL", "VI_RAISE_PLAYER_WANTED_LEVEL"]), "Clears, then raises the level to the one picked.") },
        f("player.money", Player, "Add money", Action("Add"), Never("no native for the player's money is known yet (SET_PED_MONEY only sets the cash a ped drops)"), "Adds to your balance."),
        f("player.ammo", Player, "Infinite ammo", Toggle, Game(&["SET_PED_INFINITE_AMMO_CLIP"]), "The clip never empties, no reloads."),
        f("player.weapons", Player, "Give all weapons", Action("Give"), Never("giving weapons goes through an async native that crashed the game in ScriptHook VI's tests"), "Every weapon with ammo."),
        f("player.superrun", Player, "Super run", Toggle, Game(&["SET_PED_MOVE_RATE_OVERRIDE"]), "You move faster on foot, at the run speed below."),
        f("player.runspeed", Player, "Run speed", num(1.0, 3.0, 0.1, 1.5, Fmt::Mul, false), Game(&["SET_PED_MOVE_RATE_OVERRIDE"]), "Used by super run."),
        Feat { exp: Some("the jump is ours: velocity set when you jump"), ..f("player.superjump", Player, "Super jump", Toggle, Game(&["SET_ENTITY_VELOCITY", "GET_ENTITY_FORWARD_VECTOR", "GET_ENTITY_SPEED", "IS_PED_ON_FOOT"]), "Jump (Space, or X on a pad) throws you up and on, at the height below.") },
        f("player.jumpheight", Player, "Jump strength", num(5.0, 40.0, 1.0, 14.0, Fmt::Speed, false), Game(&["SET_ENTITY_VELOCITY"]), "Upward speed of a super jump."),
        f("player.launch", Player, "Launch upwards", Action("Launch"), Game(&["SET_ENTITY_VELOCITY"]), "Throws you (or your vehicle) up."),
        f("player.invisible", Player, "Invisible", Toggle, Game(&["SET_ENTITY_VISIBLE"]), "You are not drawn."),
        f("player.noragdoll", Player, "No ragdoll", Toggle, Game(&["SET_PED_CAN_RAGDOLL"]), "You don't fall over when hit."),
        f("player.ignored", Player, "Everyone ignores you", Toggle, Game(&["SET_EVERYONE_IGNORE_PLAYER"]), "People don't react to you."),
        f("player.police", Player, "Police ignore you", Toggle, Game(&["SET_POLICE_IGNORE_PLAYER"]), "The police don't react to you."),
        f("player.breath", Player, "Unlimited breath", Toggle, Game(&["SET_PED_MAX_TIME_UNDERWATER"]), "Stay under water as long as you like."),
        f("player.freeze", Player, "Freeze in place", Toggle, Game(&["FREEZE_ENTITY_POSITION"]), "You can't move (nor be moved)."),
        // ----------------------------------------------------------- vehicle
        f("veh.repair", Vehicle, "Repair", Action("Repair"), Game(&["SET_VEHICLE_FIXED"]), "The vehicle you are in, as new."),
        f("veh.god", Vehicle, "Indestructible", Toggle, Game(&["SET_ENTITY_INVINCIBLE", "SET_VEHICLE_STRONG", "SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED"]), "The vehicle you are in takes no damage."),
        f("veh.autorepair", Vehicle, "Auto repair", Toggle, Game(&["SET_VEHICLE_FIXED", "GET_VEHICLE_BODY_HEALTH"]), "Repaired whenever it is damaged."),
        f("veh.boost", Vehicle, "Boost", Action("Boost"), Game(&["SET_VEHICLE_FORWARD_SPEED", "GET_ENTITY_SPEED"]), "A push forward, by the amount below."),
        f("veh.boostamount", Vehicle, "Boost amount", num(5.0, 80.0, 5.0, 25.0, Fmt::Speed, false), Game(&["SET_VEHICLE_FORWARD_SPEED"]), "Speed a boost adds."),
        f("veh.stop", Vehicle, "Stop dead", Action("Stop"), Game(&["SET_VEHICLE_FORWARD_SPEED"]), "Speed to zero at once."),
        f("veh.flip", Vehicle, "Flip upright", Action("Flip"), Game(&["SET_VEHICLE_ON_GROUND_PROPERLY"]), "Back on its wheels."),
        f("veh.engine", Vehicle, "Start the engine", Action("Start"), Game(&["SET_VEHICLE_ENGINE_ON"]), "At once."),
        Feat { exp: Some(GUIDE), ..f("veh.power", Vehicle, "Engine power", num(1.0, 10.0, 0.5, 1.0, Fmt::Mul, false), Game(&["SET_VEHICLE_CHEAT_POWER_INCREASE"]), "More power than the engine has (held while above 1x).") },
        Feat { exp: Some(GUIDE), ..f("veh.nogravity", Vehicle, "No gravity", Toggle, Game(&["SET_VEHICLE_GRAVITY"]), "The vehicle floats.") },
        Feat { exp: Some("ScriptHook VI saw no effect yet (the engine may want an owning script)"), ..f("veh.delete", Vehicle, "Delete", Action("Delete"), Game(&["SET_ENTITY_AS_MISSION_ENTITY", "DELETE_VEHICLE"]), "Removes the vehicle you are in.") },
        // ------------------------------------------------------------- world
        f("world.hour", World, "Hour", num(0.0, 23.0, 1.0, 12.0, Fmt::Hour, true), Game(&["SET_CLOCK_TIME", "GET_CLOCK_MINUTES"]), "Sets the clock (left and right step an hour)."),
        f("world.minute", World, "Minute", num(0.0, 55.0, 5.0, 0.0, Fmt::Minute, true), Game(&["SET_CLOCK_TIME", "GET_CLOCK_HOURS"]), "Sets the minutes."),
        f("world.freezetime", World, "Freeze time of day", Toggle, Game(&["PAUSE_CLOCK"]), "The clock stops."),
        f("world.weather", World, "Weather", choice(WEATHERS, 0, true), Game(&["SET_WEATHER_TYPE"]), "Changes the weather at once. Unnamed ones are the hashes the game's scripts pass."),
        f("world.weatherhold", World, "Hold the weather", Toggle, Game(&["SET_WEATHER_TYPE"]), "Keeps the weather picked above."),
        f("world.weatherrandom", World, "Random weather", Action("Random"), Game(&["SET_RANDOM_WEATHER_TYPE"]), "The game picks."),
        f("world.weatherclear", World, "Clear the weather override", Action("Clear"), Game(&["CLEAR_OVERRIDE_WEATHER", "CLEAR_WEATHER_TYPE_PERSIST"]), "The game's own weather again."),
        Feat { exp: Some("no readable effect in ScriptHook VI's tests"), ..f("world.rain", World, "Rain", num(0.0, 1.0, 0.1, 0.0, Fmt::F1, true), Game(&["SET_RAIN"]), "Rain strength.") },
        Feat { exp: Some("no readable effect in ScriptHook VI's tests"), ..f("world.wind", World, "Wind", num(0.0, 12.0, 0.5, 0.0, Fmt::Speed, true), Game(&["SET_WIND_SPEED"]), "Wind speed.") },
        f("world.traffic", World, "Traffic density", num(0.0, 2.0, 0.1, 1.0, Fmt::Mul, false), Game(&["SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME"]), "Cars on the road (held every frame while not 1x)."),
        Feat { exp: Some(GUIDE), ..f("world.peds", World, "Pedestrian density", num(0.0, 2.0, 0.1, 1.0, Fmt::Mul, false), Game(&["SET_PED_DENSITY_MULTIPLIER_THIS_FRAME", "SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME"]), "People on the street (held every frame while not 1x).") },
        f("world.nocops", World, "No random police", Toggle, Game(&["SET_CREATE_RANDOM_COPS"]), "No police patrols appear by themselves."),
        Feat { exp: Some(GUIDE), ..f("world.gravity", World, "Gravity", choice(GRAVITY, 0, true), Game(&["SET_GRAVITY_LEVEL"]), "For everything in the world.") },
        f("world.timescale", World, "Game speed", num(0.1, 1.0, 0.1, 1.0, Fmt::Mul, false), Game(&["SET_TIME_SCALE"]), "Slow motion (held every frame while below 1x)."),
        f("world.gamepause", World, "Pause the game", Toggle, Game(&["SET_GAME_PAUSED"]), "The game's own pause, without its menu."),
        f("world.fires", World, "Put out fires nearby", Action("Put out"), Game(&["STOP_FIRE_IN_RANGE", "GET_ENTITY_COORDS"]), "Within 50 m of you."),
        // ---------------------------------------------------------- teleport
        Feat { exp: Some("the waypoint's height is often unknown: your own is kept then"), ..f("tp.waypoint", Teleport, "To the map waypoint", Action("Go"), Game(&["IS_WAYPOINT_ACTIVE", "_GET_WAYPOINT_COORDS", "SET_ENTITY_COORDS", "GET_ENTITY_COORDS"]), "Moves you (or your vehicle) to the waypoint set on the map.") },
        f("tp.save", Teleport, "Save this spot", Action("Save"), Game(&["GET_ENTITY_COORDS", "GET_ENTITY_HEADING"]), "Adds where you stand to the saved places below (kept across starts)."),
        f("tp.coords", Teleport, "Go to coordinates", Edit, Game(&["SET_ENTITY_COORDS"]), "Enter, type x y z (spaces or commas between them), Enter."),
        f("tp.forward", Teleport, "Step forward", Action("Step"), Game(&["SET_ENTITY_COORDS", "GET_ENTITY_FORWARD_VECTOR"]), "By the distance below."),
        f("tp.up", Teleport, "Step up", Action("Up"), Game(&["SET_ENTITY_COORDS"]), "By the distance below."),
        f("tp.down", Teleport, "Step down", Action("Down"), Game(&["SET_ENTITY_COORDS"]), "By the distance below."),
        f("tp.step", Teleport, "Step distance", num(1.0, 100.0, 1.0, 5.0, Fmt::Metres, false), Game(&["SET_ENTITY_COORDS"]), "For the steps above."),
        Feat { exp: Some("the camera's angle order is GTA V's"), ..f("tp.noclip", Teleport, "No-clip", Toggle, Game(&["FREEZE_ENTITY_POSITION", "SET_ENTITY_COORDS", "GET_ENTITY_COORDS", "GET_GAMEPLAY_CAM_ROT"]), "Fly through anything: W A S D where the camera looks, Space up, Ctrl down, Shift faster.") },
        f("tp.noclipspeed", Teleport, "No-clip speed", num(1.0, 60.0, 1.0, 10.0, Fmt::Speed, false), Game(&["SET_ENTITY_COORDS"]), "Metres a second."),
        // ------------------------------------------------------------ camera
        Feat { exp: Some("not tried in this game yet"), ..f("cam.free", Camera, "Free camera", Toggle, Game(&["CREATE_CAMERA_WITH_PARAMS", "SET_CAM_ACTIVE", "RENDER_SCRIPT_CAMS", "SET_CAM_COORD", "SET_CAM_ROT", "DESTROY_CAM", "GET_GAMEPLAY_CAM_COORD", "GET_GAMEPLAY_CAM_ROT", "FREEZE_ENTITY_POSITION"]), "A camera of its own: W A S D move, Space and Ctrl up and down, arrow keys look, Shift faster. You stay frozen meanwhile.") },
        f("cam.speed", Camera, "Free camera speed", num(1.0, 60.0, 1.0, 10.0, Fmt::Speed, false), Game(&["SET_CAM_COORD"]), "Metres a second."),
        Feat { exp: Some("not tried in this game yet"), ..f("cam.fov", Camera, "Field of view", num(20.0, 120.0, 5.0, 50.0, Fmt::Int, true), Game(&["SET_CAM_FOV"]), "Of the free camera, in degrees.") },
        f("cam.shake", Camera, "Stop camera shake", Action("Stop"), Game(&["STOP_GAMEPLAY_CAM_SHAKING"]), "Ends a shake the game started."),
        // ---------------------------------------------------------- cutscene
        f("cut.skip", Cutscene, "Skip cutscene", Action("Skip"), Layer, "Holds the skip key below as a player would (keyboard and the first pad)."),
        f("cut.key", Cutscene, "Skip key", choice(SKIP_KEYS, 0, false), Layer, "Which key the skip holds (Space is the pad's X)."),
        f("cut.hold", Cutscene, "Hold for", num(0.5, 5.0, 0.5, 1.5, Fmt::Secs, false), Layer, "How long the skip holds it."),
        // ----------------------------------------------------------- session
        f("ses.pause", Session, "Freeze frame", Toggle, Layer, "Stops the game at its next frame (Pause/Break toggles it too). At most 20 s: the game's own watchdog gives up after 30."),
        f("ses.step", Session, "Step one frame", Action("Step"), Layer, "One frame, then frozen again."),
        f("ses.cap", Session, "Frame cap", choice(CAPS, 0, false), Layer, "Only slows: below 15 fps game time slows too (slow motion)."),
        f("ses.panel", Session, "Stats panel (F3)", Toggle, Layer, "The numbers panel in the corner (diagnostics builds)."),
        f("ses.mods", Session, "Renderer mods", Toggle, Layer, "Kitty6's mods\\*.k6mod rules (every-n-frames ones) on or off."),
        f("ses.log", Session, "Log level ceiling", choice(&victory_core::logging::CEILINGS, 0, false), Layer, "Quiets the log without a restart (never louder than started)."),
        // ----------------------------------------------------------- overlay
        f("ui.scale", Overlay, "Size", choice(SCALES, 2, false), Layer, "Of everything the overlay draws."),
        f("ui.toasts", Overlay, "Notices while closed", Toggle, Layer, "Results of keys and holds show at the top right even with the overlay closed."),
        f("ui.hints", Overlay, "Key hints", Toggle, Layer, "The line of keys at the bottom."),
        f("ui.remember", Overlay, "Remember toggles", Toggle, Layer, "Trainer toggles come back on at the next start (numbers are always kept)."),
        f("ui.clearfav", Overlay, "Clear favourites", Action("Clear"), Layer, "Empties the Favourites list."),
    ];
    // Spawning by name: listed from the model list ScriptHook VI's trainer reads.
    let models = models();
    if models.is_empty() {
        v.push(f("spawn.none", Spawn, "Spawn a vehicle by name", Action("Spawn"), Never(SPAWN_WHY), "Needs a model list: shvi\\trainer_models.txt (one name a line) beside shvi_core.dll."));
    }
    for m in models {
        let label: &'static str = Box::leak(format!("Spawn {m}").into_boxed_str());
        let id: &'static str = Box::leak(format!("spawn.{m}").into_boxed_str());
        v.push(f(id, Spawn, label, Action("Spawn"), Never(SPAWN_WHY), "Spawns the vehicle in front of you."));
    }
    v
}

const SPAWN_WHY: &str = "spawning needs a script wrapper only ScriptHook VI's own trainer builds (experimental there); not callable from here yet";

/// Vehicle names for the spawn list: `trainer_models.txt` beside the
/// loaded `shvi_core.dll`, else `kitty6-vehicles.txt` beside the settings file.
fn models() -> Vec<String> {
    let mut files: Vec<PathBuf> = std::env::var("VICTORY_LOAD_DLLS")
        .unwrap_or_default()
        .split(';')
        .filter(|p| !p.trim().is_empty())
        .filter_map(|p| PathBuf::from(p.trim()).parent().map(|d| d.join("trainer_models.txt")))
        .collect();
    if let Some(dir) = crate::settings::settings_file().and_then(|p| p.parent().map(PathBuf::from)) {
        files.push(dir.join("kitty6-vehicles.txt"));
    }
    for file in files {
        if let Ok(text) = std::fs::read_to_string(&file) {
            let mut names: Vec<String> =
                text.lines().map(|l| l.split('#').next().unwrap_or("").trim().to_owned()).filter(|l| !l.is_empty()).collect();
            names.dedup();
            names.truncate(2000);
            return names;
        }
    }
    Vec::new()
}

/// A saved place.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub name: String,
    pub at: [f32; 3],
    pub heading: f32,
}

/// The values the player set, favourites and saved places, kept in
/// `kitty6-trainer.txt` beside the settings file.
#[derive(Default)]
pub(crate) struct Store {
    pub vals: HashMap<String, f32>,
    pub favs: Vec<String>,
    pub spots: Vec<Spot>,
    dirty: bool,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn store_path() -> Option<PathBuf> {
    crate::settings::settings_file().and_then(|p| p.parent().map(|d| d.join("kitty6-trainer.txt")))
}

/// Runs `f` on the store (read from its file the first time).
pub(crate) fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let store = guard.get_or_insert_with(|| {
        let text = store_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Store::parse(&text)
    });
    f(store)
}

/// The values now, for the game thread (never waits: `None` while the
/// overlay holds them).
pub(crate) fn try_values() -> Option<HashMap<String, f32>> {
    STORE.try_lock().ok().and_then(|s| s.as_ref().map(|s| s.vals.clone()))
}

impl Store {
    pub(crate) fn parse(text: &str) -> Store {
        let mut s = Store::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "fav" => s.favs.push(v.to_owned()),
                "spot" => {
                    let p: Vec<&str> = v.split('|').collect();
                    if let [name, x, y, z, h] = p[..]
                        && let (Ok(x), Ok(y), Ok(z), Ok(h)) = (x.parse(), y.parse(), z.parse(), h.parse())
                    {
                        s.spots.push(Spot { name: name.to_owned(), at: [x, y, z], heading: h });
                    }
                }
                _ => {
                    if let Ok(n) = v.parse::<f32>()
                        && n.is_finite()
                    {
                        s.vals.insert(k.to_owned(), n);
                    }
                }
            }
        }
        s
    }

    pub(crate) fn text(&self, toggles: &[&str], remember: bool) -> String {
        let mut out = String::from("# Kitty6 trainer (F4): values, favourites and saved places. Written by the overlay.\r\n");
        let mut keys: Vec<&String> = self.vals.keys().collect();
        keys.sort();
        for k in keys {
            // Toggles come back on only when asked to (ui.remember); the overlay's own always do.
            if !remember && toggles.contains(&k.as_str()) && !k.starts_with("ui.") {
                continue;
            }
            out.push_str(&format!("{k}={}\r\n", self.vals[k]));
        }
        for f in &self.favs {
            out.push_str(&format!("fav={f}\r\n"));
        }
        for p in &self.spots {
            let name = p.name.replace(['|', '\r', '\n'], " ");
            out.push_str(&format!("spot={name}|{:.2}|{:.2}|{:.2}|{:.1}\r\n", p.at[0], p.at[1], p.at[2], p.heading));
        }
        out
    }
}

/// Marks the store changed (written within a second by [`Trainer::save_if_due`]).
fn touch(s: &mut Store) {
    s.dirty = true;
}

/// [`touch`], for the game side.
pub(crate) fn with_store_touch(s: &mut Store) {
    touch(s);
}

pub(crate) fn get(id: &str) -> Option<f32> {
    with_store(|s| s.vals.get(id).copied())
}

/// What the overlay's own switches say.
pub(crate) fn ui_on(id: &str, default: bool) -> bool {
    get(id).map_or(default, |v| v != 0.0)
}

pub(crate) fn ui_scale() -> f32 {
    let i = get("ui.scale").map_or(2, |v| v as usize).min(SCALES.len() - 1);
    [0.8, 0.9, 1.0, 1.15, 1.3, 1.5][i]
}

/// The trainer on the overlay's side.
pub(crate) struct Trainer {
    feats: Vec<Feat>,
    saved: Instant,
}

impl Trainer {
    pub(crate) fn new() -> Trainer {
        let feats = catalogue();
        // Defaults for what has none yet; toggles start off unless remembered.
        with_store(|s| {
            for f in &feats {
                let def = match f.kind {
                    Kind::Num { def, .. } => Some(def),
                    Kind::Choice { def, .. } => Some(def as f32),
                    _ => None,
                };
                if let Some(def) = def {
                    s.vals.entry(f.id.to_owned()).or_insert(def);
                }
            }
            for (id, on) in [("ui.toasts", 1.0), ("ui.hints", 1.0)] {
                s.vals.entry(id.to_owned()).or_insert(on);
            }
            // The skip key from K6_SKIP_KEYS, when it names one of ours.
            if let Ok(k) = std::env::var("K6_SKIP_KEYS")
                && let Some(i) = SKIP_KEYS.iter().position(|n| n.eq_ignore_ascii_case(k.trim()))
            {
                s.vals.insert("cut.key".into(), i as f32);
            }
        });
        Trainer { feats, saved: Instant::now() }
    }

    pub(crate) fn feat(&self, id: &str) -> Option<&Feat> {
        self.feats.iter().find(|f| f.id == id)
    }

    fn avail(&self, f: &Feat) -> Avail {
        let exp = |a: Avail| match (a, f.exp) {
            (Avail::Ready, Some(why)) => Avail::Experimental(why.to_owned()),
            (a, _) => a,
        };
        match f.needs {
            Needs::Never(why) => Avail::Off(why.to_owned()),
            Needs::Layer => exp(match f.id {
                "ses.panel" if crate::hooks::panel().is_none() => Avail::Off("the stats panel is in diagnostics builds only".into()),
                "ses.mods" if crate::hooks::mods().is_none() => Avail::Off("the renderer mods are not hooked in this build".into()),
                "ses.cap" if crate::hooks::frame_cap().is_none() => Avail::Off("the frame cap is not hooked in this build".into()),
                _ => Avail::Ready,
            }),
            Needs::Game(natives) => match crate::shvi::why_not() {
                Some(why) => Avail::Off(why),
                None => match natives.iter().find(|n| !crate::shvi::exists(n)) {
                    Some(n) => Avail::Off(format!("{n} is not in ScriptHook VI's native table (install its full table)")),
                    None => exp(Avail::Ready),
                },
            },
        }
    }

    /// The rows of a category (Favourites: those marked), or of every
    /// category matching `search`.
    pub(crate) fn rows(&self, cat: Cat, search: &str) -> Vec<Row> {
        let (vals, favs, spots) = with_store(|s| (s.vals.clone(), s.favs.clone(), s.spots.clone()));
        let read = crate::game::readout();
        let mut rows = Vec::new();
        for f in &self.feats {
            let listed = if !search.trim().is_empty() {
                true
            } else if cat == Cat::Fav {
                favs.iter().any(|x| x == f.id)
            } else {
                f.cat == cat
            };
            if !listed {
                continue;
            }
            let v = vals.get(f.id).copied();
            let value = match f.kind {
                Kind::Toggle => Value::Toggle(match f.id {
                    "ses.pause" => crate::paused(),
                    "ses.panel" => crate::hooks::panel().is_some_and(|(on, _)| on()),
                    "ses.mods" => crate::hooks::mods().is_some_and(|(on, _)| on()),
                    _ => v.unwrap_or(0.0) != 0.0,
                }),
                Kind::Action(b) => Value::Button(b),
                Kind::Num { def, fmt, .. } => Value::Pick(shown(v.unwrap_or(def), fmt)),
                Kind::Choice { opts, def, .. } => {
                    let i = match f.id {
                        "ses.log" => usize::from(victory_core::logging::ceiling()),
                        _ => v.map_or(def, |v| v as usize),
                    };
                    Value::Pick(opts.get(i).copied().unwrap_or("?").to_owned())
                }
                Kind::Edit => Value::Edit(if read.ped { format!("{:.1} {:.1} {:.1}", read.pos[0], read.pos[1], read.pos[2]) } else { String::new() }),
            };
            let mut row = Row::new(f.id, f.cat.name(), f.label, value).help(f.help).avail(self.avail(f));
            row.fav = Some(favs.iter().any(|x| x == f.id));
            rows.push(row);
            // The saved places follow "Save this spot".
            if f.id == "tp.save" && (cat == Cat::Teleport || !search.trim().is_empty()) {
                for (i, p) in spots.iter().enumerate() {
                    let mut row = Row::new(
                        format!("tp.spot.{i}"),
                        Cat::Teleport.name(),
                        format!("{}  ({:.0}, {:.0}, {:.0})", p.name, p.at[0], p.at[1], p.at[2]),
                        Value::Button("Go"),
                    )
                    .help("A saved place. Enter goes there, Delete forgets it.")
                    .avail(self.avail(&Feat { id: "tp.spot", cat: Cat::Teleport, label: "", help: "", kind: Kind::Action("Go"), needs: Needs::Game(&["SET_ENTITY_COORDS"]), exp: None }));
                    row.fav = None;
                    rows.push(row);
                }
            }
        }
        if !search.trim().is_empty() {
            rows.retain(|r| r.matches(search));
        }
        rows
    }

    /// Does `act` on row `id`; the outcome now, or `None` when the game
    /// thread will tell it ([`crate::game::take_results`]).
    pub(crate) fn act(&mut self, id: &str, act: Act) -> Option<Outcome> {
        if let Some(i) = id.strip_prefix("tp.spot.").and_then(|i| i.parse::<usize>().ok()) {
            return self.spot(i, act);
        }
        let f = self.feat(id)?.clone();
        if act == Act::Delete {
            return None;
        }
        match self.avail(&f) {
            Avail::Off(why) => return Some(Err(why)),
            Avail::Ready | Avail::Experimental(_) => {}
        }
        let cur = get(f.id);
        // The new value, if the act changes one.
        let new = match (f.kind, &act) {
            (Kind::Toggle, Act::Activate | Act::Step(..)) => Some(if self.toggle_on(f.id, cur) { 0.0 } else { 1.0 }),
            (Kind::Num { min, max, step, def, .. }, Act::Step(d, big)) => {
                let step = step * if *big { 10.0 } else { 1.0 };
                let v = cur.unwrap_or(def) + step * *d as f32;
                // Hours and minutes go round.
                Some(match f.id {
                    "world.hour" => (v + 24.0) % 24.0,
                    "world.minute" => (v + 60.0) % 60.0,
                    _ => v.clamp(min, max),
                })
            }
            (Kind::Num { .. }, Act::Activate) => cur,
            (Kind::Choice { opts, def, .. }, Act::Step(d, _)) => {
                let i = match f.id {
                    "ses.log" => i32::from(victory_core::logging::ceiling()),
                    _ => cur.map_or(def as i32, |v| v as i32),
                };
                Some((i + d).rem_euclid(opts.len() as i32) as f32)
            }
            (Kind::Choice { def, .. }, Act::Activate) => cur.or(Some(def as f32)),
            _ => None,
        };
        if let Some(v) = new {
            with_store(|s| {
                s.vals.insert(f.id.to_owned(), v);
                touch(s);
            });
        }
        let v = new.or(cur).unwrap_or(0.0);
        match f.needs {
            Needs::Layer => Some(self.layer(&f, v)),
            Needs::Never(why) => Some(Err(why.to_owned())),
            Needs::Game(_) => {
                let send = match f.kind {
                    Kind::Toggle | Kind::Action(_) => true,
                    Kind::Num { apply, .. } | Kind::Choice { apply, .. } => apply,
                    Kind::Edit => matches!(act, Act::Text(_)),
                };
                if !send {
                    // A value a hold uses: said at once.
                    return Some(Ok(format!("{}: {}", f.label, self.value_text(&f, v))));
                }
                let text = match act {
                    Act::Text(t) => Some(t),
                    _ => None,
                };
                crate::game::queue(f.id, v, text);
                None
            }
        }
    }

    fn toggle_on(&self, id: &str, cur: Option<f32>) -> bool {
        match id {
            "ses.pause" => crate::paused(),
            "ses.panel" => crate::hooks::panel().is_some_and(|(on, _)| on()),
            "ses.mods" => crate::hooks::mods().is_some_and(|(on, _)| on()),
            _ => cur.unwrap_or(0.0) != 0.0,
        }
    }

    fn value_text(&self, f: &Feat, v: f32) -> String {
        match f.kind {
            Kind::Toggle => if v != 0.0 { "ON" } else { "OFF" }.to_owned(),
            Kind::Num { fmt, .. } => shown(v, fmt),
            Kind::Choice { opts, .. } => opts.get(v as usize).copied().unwrap_or("?").to_owned(),
            _ => String::new(),
        }
    }

    /// A layer feature, done now.
    fn layer(&mut self, f: &Feat, v: f32) -> Outcome {
        let on = v != 0.0;
        match f.id {
            "cut.skip" => {
                let key = SKIP_KEYS[get("cut.key").map_or(0, |k| k as usize).min(SKIP_KEYS.len() - 1)];
                let hold = get("cut.hold").unwrap_or(1.5);
                crate::hold_key(crate::keynames::key(if key == "Back" { "Backspace" } else { key }).unwrap_or(0x20), Duration::from_secs_f32(hold));
                Ok(format!("Skip: holding {key} for {hold:.1} s"))
            }
            "ses.pause" => {
                crate::set_paused(on);
                Ok(if on { "Frozen (20 s at most; F4 or Pause/Break resumes)".into() } else { "Running".into() })
            }
            "ses.step" => {
                crate::step();
                Ok("One frame".into())
            }
            "ses.cap" => {
                let cap = CAPS[(v as usize).min(CAPS.len() - 1)];
                let interval = cap.parse::<f64>().ok().map(|fps| Duration::from_secs_f64(1.0 / fps));
                match crate::hooks::frame_cap() {
                    Some(set) => {
                        set(interval);
                        Ok(format!("Frame cap: {cap}"))
                    }
                    None => Err("the frame cap is not hooked in this build".into()),
                }
            }
            "ses.panel" => match crate::hooks::panel() {
                Some((_, set)) => {
                    set(on);
                    Ok(format!("Stats panel {}", if on { "shown" } else { "hidden" }))
                }
                None => Err("the stats panel is in diagnostics builds only".into()),
            },
            "ses.mods" => match crate::hooks::mods() {
                Some((now, toggle)) => {
                    let is = if now() != on { toggle() } else { now() };
                    Ok(format!("Renderer mods {}", if is { "on" } else { "off" }))
                }
                None => Err("the renderer mods are not hooked in this build".into()),
            },
            "ses.log" => {
                victory_core::logging::set_ceiling(v as u8);
                Ok(format!("Log ceiling: {}", victory_core::logging::CEILINGS[usize::from(victory_core::logging::ceiling())]))
            }
            "ui.clearfav" => {
                with_store(|s| {
                    s.favs.clear();
                    touch(s);
                });
                Ok("Favourites cleared".into())
            }
            _ => Ok(format!("{}: {}", f.label, self.value_text(f, v))),
        }
    }

    fn spot(&mut self, i: usize, act: Act) -> Option<Outcome> {
        let spot = with_store(|s| s.spots.get(i).cloned())?;
        match act {
            Act::Delete => {
                with_store(|s| {
                    if i < s.spots.len() {
                        s.spots.remove(i);
                    }
                    touch(s);
                });
                Some(Ok(format!("Forgot {}", spot.name)))
            }
            Act::Activate => {
                if let Some(why) = crate::shvi::why_not() {
                    return Some(Err(why));
                }
                crate::game::queue("tp.spot", 0.0, Some(format!("{} {} {} {}|{}", spot.at[0], spot.at[1], spot.at[2], spot.heading, spot.name)));
                None
            }
            _ => None,
        }
    }

    /// Marks or unmarks a favourite.
    pub(crate) fn toggle_fav(&mut self, id: &str) -> Option<Outcome> {
        let label = self.feat(id)?.label;
        Some(Ok(with_store(|s| {
            touch(s);
            if let Some(i) = s.favs.iter().position(|x| x == id) {
                s.favs.remove(i);
                format!("{label}: not a favourite")
            } else {
                s.favs.push(id.to_owned());
                format!("{label}: added to Favourites")
            }
        })))
    }

    /// Writes the store when it changed (at most once a second).
    pub(crate) fn save_if_due(&mut self, now: bool) {
        if !now && self.saved.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.saved = Instant::now();
        let toggles: Vec<&str> = self.feats.iter().filter(|f| matches!(f.kind, Kind::Toggle)).map(|f| f.id).collect();
        let remember = ui_on("ui.remember", false);
        let text = with_store(|s| {
            if !s.dirty {
                return None;
            }
            s.dirty = false;
            Some(s.text(&toggles, remember))
        });
        if let (Some(text), Some(path)) = (text, store_path()) {
            if let Err(e) = std::fs::write(&path, text) {
                tracing::warn!(path = %path.display(), error = %e, "trainer values not saved");
            }
        }
    }
}

/// A number as a row shows it.
pub(crate) fn shown(v: f32, fmt: Fmt) -> String {
    match fmt {
        Fmt::Int => format!("{v:.0}"),
        Fmt::F1 => format!("{v:.1}"),
        Fmt::Mul => format!("{v:.1}x"),
        Fmt::Hour => format!("{:02}:00", v as i32),
        Fmt::Minute => format!(":{:02}", v as i32),
        Fmt::Secs => format!("{v:.1} s"),
        Fmt::Metres => format!("{v:.0} m"),
        Fmt::Speed => format!("{v:.0} m/s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_reads_back_what_it_writes() {
        let mut s = Store::default();
        s.vals.insert("player.runspeed".into(), 1.5);
        s.vals.insert("player.god".into(), 1.0);
        s.vals.insert("ui.toasts".into(), 0.0);
        s.favs.push("veh.repair".into());
        s.spots.push(Spot { name: "Beach | pier".into(), at: [1.0, -2.5, 30.25], heading: 90.0 });
        let text = s.text(&["player.god", "ui.toasts"], false);
        let back = Store::parse(&text);
        assert_eq!(back.vals.get("player.runspeed"), Some(&1.5));
        assert_eq!(back.vals.get("player.god"), None, "toggles are not remembered unless asked");
        assert_eq!(back.vals.get("ui.toasts"), Some(&0.0), "the overlay's own switches always are");
        assert_eq!(back.favs, ["veh.repair"]);
        assert_eq!(back.spots[0].name, "Beach   pier");
        assert_eq!(back.spots[0].at, [1.0, -2.5, 30.25]);
        let remembered = Store::parse(&s.text(&["player.god"], true));
        assert_eq!(remembered.vals.get("player.god"), Some(&1.0));
    }

    #[test]
    fn every_feature_has_a_unique_id_and_words() {
        let feats = catalogue();
        for (i, f) in feats.iter().enumerate() {
            assert!(!f.label.is_empty() && !f.help.is_empty(), "{}", f.id);
            assert!(feats[..i].iter().all(|g| g.id != f.id), "duplicate {}", f.id);
        }
        // Dense enough to be worth a tab: every category but Favourites has rows.
        for cat in Cat::ALL.iter().filter(|c| **c != Cat::Fav) {
            assert!(feats.iter().any(|f| f.cat == *cat), "{cat:?}");
        }
    }

    #[test]
    fn numbers_show_in_their_units() {
        assert_eq!(shown(7.0, Fmt::Hour), "07:00");
        assert_eq!(shown(1.5, Fmt::Mul), "1.5x");
        assert_eq!(shown(25.0, Fmt::Speed), "25 m/s");
    }
}
