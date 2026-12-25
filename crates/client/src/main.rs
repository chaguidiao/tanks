//! Tanks client: title, main menu, scenario/map select, game, terrain editor, scenario editor.
//!
//! ```text
//! client                                   title screen → main menu
//! client [--screen title|main|play|edit-scenario|edit-terrain|database|options]
//! client [--scenario <id>] [--map <id>] [--edit] [--scenario-editor] [--pause]
//!        [--screenshot <png> [--frames <n>] [--order <unit-or-platoon>:<x>,<y>[,<x>,<y>..]] [--bp <platoon>:<x>,<y>,<deg>]
//!         [--pl -:<x>,<y>,<x>,<y>..] [--plan <platoon>:<x>,<y>,..|@<plan.ron> [--plan-draft]]
//!         [--advance <s>] [--code-word <name>] [--advance <s>].. [--aar] [--save-replay <ron>]
//!         [--aar-replay <ron>] (re-simulate a saved replay and open its AAR)
//!         [--zoom <m-per-px>] [--center <x>,<y>] [--layer relief|slope|traffic|cover]]
//!         [--rclick <x>,<y>[,<hold_s>]] [--click <x>,<y>] [--keys <k>,..]
//! ```
//! Any game or editor option starts that screen directly (scripted checks); `--pause` opens
//! its menu. `--keys enter,wait30,down,esc` injects one key per frame (menu-flow checks).
//! `--advance` and `--code-word` run in the order given (a plan released by a code word).
//! Screenshot runs use default options and never write the options file.

mod aar;
mod database;
mod drawings;
mod editor;
mod format;
mod game;
mod hud;
mod keys;
mod lang;
mod mapscreen;
mod menu;
mod operation;
mod quick;
mod render;
mod scenedit;
mod settings;
mod sfx;
mod style;
mod symbols;
mod userdata;
mod view;
mod workshop;

use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use sim_data::{BattleParams, DataSet, MapRef, ScenarioDef};
use terragen::workflow;
use terrain::{AuthoringPackage, BakedMap};

use crate::game::{Cmd, Game};
use crate::mapscreen::{Ctx, MapScreen, Request};
use crate::menu::{Backdrop, MapEntry, MapList, MenuAction, Opt, Purpose, ScenarioEntry, ScenarioList};
use crate::render::{Gfx, Input, Key};
use crate::settings::Settings;
use crate::view::BaseLayer;

struct Opts {
    scenario: Option<String>,
    map: Option<String>,
    edit: bool,
    scenario_editor: bool,
    screen: Option<String>,
    pause: bool,
    /// `--shift`: hold Shift during `--rclick`.
    shift: bool,
    aar: bool,
    save_replay: Option<String>,
    /// `--aar-replay <ron>`: re-simulate a saved replay and open the AAR on it (TODO J6).
    aar_replay: Option<String>,
    screenshot: Option<String>,
    frames: u32,
    /// ("--order" | "--bp", callsign, numbers)
    orders: Vec<(String, String, Vec<f64>)>,
    /// `--plan <platoon>:<x>,<y>,..` or `--plan <platoon>:@<file.ron>` (a `Plan` in RON).
    plans: Vec<(String, String)>,
    /// Leave `--plan` as a draft on the map instead of sending it.
    plan_draft: bool,
    /// `--advance <s>` and `--code-word <name>`, in argument order.
    timeline: Vec<Step>,
    zoom: Option<f64>,
    /// `--map-style night|paper` (screenshots).
    map_style: Option<String>,
    /// `--ui-scale 1.5` (screenshots).
    ui_scale: Option<f32>,
    center: Option<[f64; 2]>,
    layer: Option<String>,
    select: Option<String>,
    press: Option<String>,
    keys: Option<String>,
    /// `--rclick x,y[,hold_s]`: right click at a screen position (held = context menu).
    rclick: Option<([f32; 2], f32)>,
    /// `--click x,y`: left click at a screen position (after `--rclick`, before `--keys`).
    click: Option<[f32; 2]>,
}

impl Opts {
    /// A game or editor option was given: skip the menus.
    fn direct(&self) -> bool {
        self.scenario.is_some()
            || self.map.is_some()
            || self.edit
            || self.scenario_editor
            || self.aar
            || self.pause
            || self.save_replay.is_some()
            || self.aar_replay.is_some()
            || !self.orders.is_empty()
            || !self.timeline.is_empty()
            || !self.plans.is_empty()
            || self.select.is_some()
            || self.press.is_some()
            || self.zoom.is_some()
            || self.center.is_some()
            || self.layer.is_some()
            || self.rclick.is_some()
            || self.click.is_some()
    }
}

enum Step {
    Advance(f64),
    CodeWord(String),
    /// `--air <asset>:<x>,<y>`: request air support on the point (CAS or attack by fire).
    Air(u32, [f64; 2]),
}

fn parse_xy(s: &str) -> Option<[f64; 2]> {
    let (x, y) = s.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

fn opts() -> Result<Opts, String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
    let mut orders = Vec::new();
    let mut plans = Vec::new();
    let mut timeline = Vec::new();
    for (i, x) in a.iter().enumerate() {
        let next = a.get(i + 1);
        match (x.as_str(), next) {
            ("--plan", Some(v)) => {
                let (cs, rest) = v.split_once(':').ok_or("--plan needs <platoon>:<points or @file>")?;
                plans.push((cs.to_owned(), rest.to_owned()));
            }
            ("--advance", Some(v)) => timeline.push(Step::Advance(v.parse().map_err(|_| "bad --advance")?)),
            ("--code-word", Some(v)) => timeline.push(Step::CodeWord(v.to_uppercase())),
            ("--air", Some(v)) => {
                let (a, xy) = v.split_once(':').ok_or("--air needs <asset>:<x>,<y>")?;
                let at = parse_xy(xy).ok_or("--air needs <asset>:<x>,<y>")?;
                timeline.push(Step::Air(a.parse().map_err(|_| "bad --air asset")?, at));
            }
            _ => {}
        }
        if x == "--order" || x == "--bp" || x == "--pl" {
            let v = a.get(i + 1).ok_or("--order/--bp needs <callsign>:<numbers>")?;
            let (cs, nums) = v.split_once(':').ok_or("--order/--bp needs <callsign>:<numbers>")?;
            let nums: Vec<f64> =
                nums.split(',').map(|n| n.trim().parse::<f64>().map_err(|_| "bad number")).collect::<Result<_, _>>()?;
            orders.push((x.clone(), cs.to_owned(), nums));
        }
    }
    Ok(Opts {
        scenario: get("--scenario"),
        map: get("--map"),
        edit: a.iter().any(|x| x == "--edit"),
        scenario_editor: a.iter().any(|x| x == "--scenario-editor"),
        screen: get("--screen"),
        pause: a.iter().any(|x| x == "--pause"),
        shift: a.iter().any(|x| x == "--shift"),
        aar: a.iter().any(|x| x == "--aar"),
        save_replay: get("--save-replay"),
        aar_replay: get("--aar-replay"),
        screenshot: get("--screenshot"),
        frames: get("--frames").and_then(|v| v.parse().ok()).unwrap_or(6),
        orders,
        plans,
        plan_draft: a.iter().any(|x| x == "--plan-draft"),
        timeline,
        zoom: get("--zoom").and_then(|v| v.parse().ok()),
        map_style: get("--map-style"),
        ui_scale: get("--ui-scale").and_then(|v| v.parse().ok()),
        center: get("--center").and_then(|v| parse_xy(&v)),
        layer: get("--layer"),
        select: get("--select"),
        press: get("--press"),
        keys: get("--keys"),
        rclick: match get("--rclick") {
            None => None,
            Some(v) => {
                let n: Vec<f32> =
                    v.split(',').map(|x| x.trim().parse().map_err(|_| "bad --rclick")).collect::<Result<_, _>>()?;
                match n[..] {
                    [x, y] => Some(([x, y], 0.0)),
                    [x, y, h] => Some(([x, y], h)),
                    _ => return Err("--rclick needs x,y[,hold_s]".into()),
                }
            }
        },
        click: match get("--click") {
            None => None,
            Some(v) => Some(parse_xy(&v).map(|p| [p[0] as f32, p[1] as f32]).ok_or("--click needs x,y")?),
        },
    })
}

/// A map reference for a map directory no scenario names (the map exists, so it only loads).
/// A new, empty scenario on the demo map (J1): two sides with their doctrine packs, a 45-minute
/// limit and no units; saved under its own id from the editor.
fn blank_scenario() -> sim_data::ScenarioDef {
    let side = |name: &str, doctrine: &str| sim_data::SideDef {
        name: name.into(),
        doctrine: doctrine.into(),
        tech_year: None,
        units: Vec::new(),
        ai: None,
        fire_support: Vec::new(),
        supply_points: Vec::new(),
        collection_point: None,
        platoon_crew: Vec::new(),
        crew: None,
        obstacles: Vec::new(),
        demolitions: Vec::new(),
        jammers: Vec::new(),
        radars: Vec::new(),
        air_support: Vec::new(),
    };
    sim_data::ScenarioDef {
        id: "new-scenario".into(),
        name: "NEW SCENARIO".into(),
        date: (1990, 6, 15),
        start_time_s: 8 * 3600,
        map: MapRef { id: "demo".into(), recipe: "rolling-farmland".into(), seed: 42, size_m: 8000.0 },
        seed: 1,
        sides: vec![side("BLUE", "western-combined"), side("RED", "generic-opfor")],
        objectives: Vec::new(),
        victory: Some(sim_data::VictoryDef {
            time_limit_s: 2700.0,
            objective: None,
            attacker: 1,
            destroyed_fraction: 0.7,
            meeting: false,
        }),
        weather: Default::default(),
        briefing: None,
        logistics: Vec::new(),
        assists: Default::default(),
        realism: Default::default(),
        campaign: None,
        configs: Vec::new(),
        generated: None,
    }
}

fn loose_map(id: &str) -> MapRef {
    MapRef { id: id.to_owned(), recipe: "rolling-farmland".into(), seed: 1, size_m: 8000.0 }
}

enum Screen {
    Title,
    Main,
    Scenarios(ScenarioList),
    Maps(MapList),
    Loading(Box<Loading>),
    Map(Box<MapScreen>),
    Quick(Box<quick::QuickSetup>),
    Workshop(Box<workshop::Workshop>),
    Operation(Box<operation::OperationScreen>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leave {
    MainMenu,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Overlay {
    /// Screen menu of a map screen (Esc).
    Pause,
    /// Options; `over_pause` = BACK returns to the screen menu.
    Options { over_pause: bool },
    /// Unsaved edits would be lost.
    Confirm(Leave),
    /// The game's briefing (Esc menu BRIEFING; opens with an operation battle).
    Briefing,
    /// Key rebinding (J15), opened from OPTIONS.
    Keys(keys::KeysScreen),
}

/// What a finished load opens.
enum Target {
    Game(ScenarioDef),
    /// A quick battle: generated on the loading thread once the map is ready.
    Quick,
    ScenarioEditor(ScenarioDef),
    TerrainEditor,
}

type LoadResult = Result<(Arc<BakedMap>, Option<AuthoringPackage>, Option<ScenarioDef>), String>;

enum LoadMsg {
    Log(String),
    Done(Box<LoadResult>),
}

/// A map being generated / baked / loaded on a worker thread (the window keeps drawing).
struct Loading {
    what: String,
    map_id: String,
    lines: Vec<String>,
    rx: mpsc::Receiver<LoadMsg>,
    target: Option<Target>,
    error: Option<String>,
}

struct App {
    // Screens hold textures: declared before `gfx` so they are dropped before the window.
    screen: Screen,
    previews: menu::Previews,
    /// A game left for the main menu (RESUME).
    suspended: Option<Box<MapScreen>>,
    /// The quick-battle setup while its workshop is open.
    quick_stash: Option<Box<quick::QuickSetup>>,
    overlay: Option<Overlay>,
    /// DATABASE screen, over the main menu or a map screen (which stays paused under it).
    database: Option<database::Database>,
    help: bool,
    focus: Option<usize>,
    backdrop: Backdrop,
    settings: Settings,
    /// Write option changes to disk (not in screenshot runs).
    persist: bool,
    status: String,
    data_dir: PathBuf,
    ds: Arc<DataSet>,
    font_path: PathBuf,
    t: f32,
    quit: bool,
    last_input: Input,
    /// `--keys`: injected key presses (None = an idle frame).
    script_keys: std::collections::VecDeque<Option<Key>>,
    /// `--rclick`: (screen position, seconds held, frames run).
    script_rclick: Option<([f32; 2], f32, u32)>,
    /// `--click`: (screen position, frames run).
    script_click: Option<([f32; 2], u32)>,
    script_shift: bool,
    script_mouse: Option<[f32; 2]>,
    gfx: Gfx,
}

/// `--keys` tokens: key names, single letters/digits, `waitN` = N idle frames.
fn parse_keys(s: &str) -> Result<std::collections::VecDeque<Option<Key>>, String> {
    let mut out = std::collections::VecDeque::new();
    for t in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let k = match t.to_ascii_lowercase().as_str() {
            "enter" => Key::Enter,
            "esc" => Key::Escape,
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "space" => Key::Space,
            "tab" => Key::Tab,
            "pgup" => Key::PageUp,
            "pgdn" => Key::PageDown,
            "minus" | "-" => Key::Minus,
            "equal" | "=" => Key::Equal,
            "del" => Key::Delete,
            "lbracket" => Key::LeftBracket,
            "rbracket" => Key::RightBracket,
            w if w.starts_with("type=") => {
                // `type=north_ridge`: each letter, digit, `_` (space) or `-` as one key
                for c in w[5..].chars() {
                    out.push_back(Some(match c {
                        '_' => Key::Space,
                        '-' => Key::Minus,
                        c => match c.to_digit(10) {
                            Some(d) => Key::Num(d as u8),
                            None => Key::Char(c),
                        },
                    }));
                }
                continue;
            }
            w if w.starts_with("wait") => {
                let n: usize = w[4..].parse().map_err(|_| format!("bad --keys token {t}"))?;
                out.extend(std::iter::repeat_n(None, n));
                continue;
            }
            f if f.len() > 1 && f.starts_with('f') => Key::F(f[1..].parse().map_err(|_| format!("bad key {t}"))?),
            c if c.len() == 1 => {
                let c = c.chars().next().expect("one char");
                match c.to_digit(10) {
                    Some(d) => Key::Num(d as u8),
                    None => Key::Char(c),
                }
            }
            _ => return Err(format!("bad --keys token {t}")),
        };
        out.push_back(Some(k));
    }
    Ok(out)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let o = opts()?;
    let data_dir = sim_data::find_data_dir().ok_or("cannot find data/ directory (set TANKS_DATA)")?;
    let ds = Arc::new(DataSet::load(&data_dir).map_err(|e| e.to_string())?);
    let shot = o.screenshot.is_some();
    let mut settings = if shot { Settings::default() } else { Settings::load() };
    // Scripted runs (CLI game options, screenshots) never stop themselves (M14).
    if o.direct() || shot {
        settings.auto_pause = crate::settings::AutoPause::Off;
    }
    if let Some(t) = o.map_style.as_deref().and_then(crate::style::MapTheme::from_key) {
        settings.map_theme = t;
    }
    crate::style::set_map_theme(settings.map_theme);
    crate::render::set_key_remap(settings.keys.clone());

    let mut gfx = Gfx::open(1600, 900, "TANKS", shot);
    let font_path = data_dir.join("fonts/IBMPlexMono-Medium.ttf");
    if settings.ttf_font
        && let Err(e) = gfx.load_font(&font_path)
    {
        eprintln!("warning: UI font not loaded, using the built-in font: {e}");
    }
    if !shot {
        gfx.set_fps(settings.fps_cap);
        gfx.set_fullscreen(settings.fullscreen);
    }
    gfx.set_scale(o.ui_scale.unwrap_or(settings.ui_scale));
    if !shot {
        let mut wavs: Vec<Vec<u8>> = sfx::Sfx::ALL.iter().map(|s| sfx::wav(&sfx::synth(*s))).collect();
        // Menu music (TODO V4) after the effects: sound index `Sfx::ALL.len()`.
        wavs.push(sfx::wav(&sfx::menu_music()));
        gfx.init_audio(&wavs);
    }

    let mut app = App {
        screen: Screen::Title,
        suspended: None,
        quick_stash: None,
        overlay: None,
        database: None,
        help: false,
        focus: None,
        backdrop: Backdrop::new(),
        settings,
        persist: !shot,
        status: String::new(),
        data_dir,
        previews: menu::Previews::default(),
        ds,
        font_path,
        t: 0.0,
        quit: false,
        last_input: Input::default(),
        script_keys: o.keys.as_deref().map(parse_keys).transpose()?.unwrap_or_default(),
        script_rclick: o.rclick.map(|(p, h)| (p, h, 0)),
        script_click: o.click.map(|p| (p, 0)),
        script_shift: o.shift,
        script_mouse: None,
        gfx,
    };
    if o.direct() {
        app.screen = Screen::Map(Box::new(app.direct(&o)?));
        if o.pause {
            app.overlay = Some(Overlay::Pause);
        }
    } else if let Some(s) = &o.screen {
        match s.as_str() {
            "title" => {}
            "main" => app.screen = Screen::Main,
            "play" => app.screen = Screen::Scenarios(app.scenario_list(Purpose::Play)),
            "quick" => app.screen = Screen::Quick(Box::new(app.quick_setup())),
            "operation" => {
                app.screen = Screen::Operation(Box::new(operation::OperationScreen::new(
                    app.ds.clone(),
                    app.persist,
                    Some(app.data_dir.clone()),
                )))
            }
            "workshop" => {
                app.screen = Screen::Workshop(Box::new(workshop::Workshop::new(app.ds.clone(), None, 1987, None)))
            }
            "edit-scenario" => app.screen = Screen::Scenarios(app.scenario_list(Purpose::Edit)),
            "edit-terrain" => app.screen = Screen::Maps(app.map_list()),
            "database" => {
                app.screen = Screen::Main;
                app.database = Some(database::Database::opened(&app.ds, false));
            }
            "options" => {
                app.screen = Screen::Main;
                app.overlay = Some(Overlay::Options { over_pause: false });
            }
            "keys" => {
                app.screen = Screen::Main;
                app.overlay = Some(Overlay::Keys(keys::KeysScreen::default()));
            }
            _ => return Err(format!("unknown --screen {s}")),
        }
    }

    let mut frame = 0u32;
    while !app.gfx.should_close() && !app.quit {
        app.tick()?;
        // Loads take wall-clock time: scripted runs count only frames outside them.
        if !matches!(app.screen, Screen::Loading(_)) {
            frame += 1;
        }
        if let Some(path) = &o.screenshot
            && frame >= o.frames
        {
            app.gfx.screenshot(path);
            // The contour cache (TODO N3): redraws against frames, for scripted checks.
            if let Screen::Map(ms) = &app.screen {
                eprintln!("contour layer: {} redraws in {frame} frames", ms.view.contour_redraws());
            }
            break;
        }
    }
    Ok(())
}

impl App {
    fn ctx(&self) -> Ctx<'_> {
        Ctx { ds: &self.ds, data_dir: &self.data_dir, settings: &self.settings }
    }

    /// Scripted start (CLI options): load synchronously, apply orders, advance.
    fn direct(&mut self, o: &Opts) -> Result<MapScreen, String> {
        let load = |id: &str| DataSet::load_scenario(&self.data_dir, id).map_err(|e| e.to_string());
        let replay = match &o.aar_replay {
            Some(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
                Some(sim::Replay::from_ron(&text).map_err(|e| format!("{path}: {e}"))?)
            }
            None => None,
        };
        let from_replay = match &replay {
            Some(r) => Some(match &r.scenario_def {
                Some(d) => d.clone(),
                None => load(&r.scenario)?,
            }),
            None => None,
        };
        let scenario = match (&o.scenario, &o.map) {
            _ if from_replay.is_some() => from_replay,
            (Some(s), _) => Some(load(s)?),
            (None, Some(_)) => None,
            (None, None) => Some(load("m1-move")?),
        };
        let map_ref = match (&scenario, &o.map) {
            (Some(s), _) => s.map.clone(),
            (None, Some(id)) => loose_map(id),
            _ => unreachable!(),
        };
        let map = Arc::new(
            workflow::ensure_map(&self.data_dir, &self.ds, &map_ref, |s| eprintln!("{s}"))
                .map_err(|e| e.to_string())?,
        );
        let ctx = self.ctx();
        let mut ms = match (scenario, &replay) {
            (Some(s), Some(r)) => MapScreen::replay(map, s, r, &ctx)?,
            (scenario, _) => match scenario {
                Some(s) if o.scenario_editor && !o.edit => MapScreen::scenario_editor(map, s, &ctx),
                Some(s) if !o.edit => MapScreen::game(map, s, &ctx)?,
                _ => {
                    let pkg = AuthoringPackage::load(&workflow::map_dir(&self.data_dir, &map_ref.id))
                        .map_err(|e| e.to_string())?;
                    MapScreen::terrain_editor(map_ref.id.clone(), map, pkg, &ctx)
                }
            },
        };
        if let Some(l) = &o.layer {
            ms.view.base = match l.as_str() {
                "slope" => BaseLayer::Slope,
                "traffic" => BaseLayer::Trafficability,
                "cover" => BaseLayer::LandCover,
                _ => BaseLayer::Tactical,
            };
        }
        if let Some(z) = o.zoom {
            ms.cam.mpp = z;
            ms.fit_pending = false;
        }
        if let Some(c) = o.center {
            ms.cam.centre = c;
            ms.fit_pending = false;
        }
        if let Some(g) = ms.game_mut() {
            script(g, o)?;
        }
        Ok(ms)
    }

    fn scenario_list(&self, purpose: Purpose) -> ScenarioList {
        let entries = DataSet::scenario_ids(&self.data_dir)
            .into_iter()
            .map(|id| {
                let def = DataSet::load_scenario(&self.data_dir, &id).map_err(|e| e.to_string());
                let forces = def.as_ref().map_or(Vec::new(), |d| {
                    d.sides
                        .iter()
                        .map(|s| {
                            let is_squad = |u: &&sim_data::UnitDef| u.squad.is_some();
                            let squads = s.units.iter().filter(is_squad).count();
                            let vehicles = s.units.iter().filter(|u| !is_squad(u)).map(|u| u.vehicle.as_str());
                            let force = menu::force_summary(vehicles, |v| self.ds.vehicle(v).map(|v| v.class));
                            match (squads, squads == s.units.len()) {
                                (0, _) => force,
                                (n, true) => format!("{n} {}", if n == 1 { "SQUAD" } else { "SQUADS" }),
                                (n, false) => format!("{force} · {n} {}", if n == 1 { "SQUAD" } else { "SQUADS" }),
                            }
                        })
                        .collect()
                });
                ScenarioEntry { id, def, forces }
            })
            .collect();
        let mut entries: Vec<ScenarioEntry> = entries;
        menu::sort_scenarios(&mut entries);
        if purpose == Purpose::Edit {
            entries.insert(0, ScenarioEntry { id: String::new(), def: Ok(blank_scenario()), forces: Vec::new() });
        }
        ScenarioList { purpose, entries, sel: 0, progress: crate::userdata::load_progress() }
    }

    /// Maps named by scenarios, then map directories no scenario names.
    fn map_list(&self) -> MapList {
        let mut entries: Vec<MapEntry> = Vec::new();
        for id in DataSet::scenario_ids(&self.data_dir) {
            let Ok(def) = DataSet::load_scenario(&self.data_dir, &id) else { continue };
            match entries.iter_mut().find(|e| e.map.id == def.map.id) {
                Some(e) => e.used_by.push(def.name.clone()),
                None => entries.push(MapEntry {
                    map: def.map.clone(),
                    generated: false,
                    used_by: vec![def.name.clone()],
                    new: false,
                }),
            }
        }
        let mut loose: Vec<String> = std::fs::read_dir(self.data_dir.join("maps"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("map.toml").exists())
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .filter(|id| !entries.iter().any(|e| &e.map.id == id))
            .collect();
        loose.sort();
        entries.extend(loose.iter().map(|id| MapEntry {
            map: loose_map(id),
            generated: true,
            used_by: Vec::new(),
            new: false,
        }));
        for e in &mut entries {
            e.generated = workflow::map_dir(&self.data_dir, &e.map.id).join("map.toml").exists();
        }
        // New maps from each recipe (J1), with the first seed not yet on disk.
        let mut recipes: Vec<String> = std::fs::read_dir(self.data_dir.join("recipes"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.path().file_stem().and_then(|s| s.to_str()).map(str::to_owned))
            .filter(|r| r != "mixed-test")
            .collect();
        recipes.sort();
        for r in recipes {
            let seed = (100..10_000)
                .find(|s| !workflow::map_dir(&self.data_dir, &format!("{r}-{s}")).join("map.toml").exists())
                .unwrap_or(100);
            let map = MapRef { id: format!("{r}-{seed}"), recipe: r, seed, size_m: 8000.0 };
            entries.push(MapEntry { map, generated: false, used_by: Vec::new(), new: true });
        }
        MapList { entries, sel: 0 }
    }

    fn start_load(&mut self, what: String, map: MapRef, target: Target) {
        self.start_load_with(what, map, target, None, None);
    }

    /// Load (or generate and bake) the map on a worker thread; a quick battle also generates
    /// its scenario there, on the map the setup screen may already hold.
    fn start_load_with(
        &mut self,
        what: String,
        map: MapRef,
        target: Target,
        quick: Option<BattleParams>,
        cached: Option<Arc<BakedMap>>,
    ) {
        let (tx, rx) = mpsc::channel();
        let (dir, ds) = (self.data_dir.clone(), self.ds.clone());
        let want_pkg = matches!(target, Target::TerrainEditor);
        let map_id = map.id.clone();
        std::thread::spawn(move || {
            let log = tx.clone();
            let baked = match cached {
                Some(m) => Ok(m),
                None => workflow::ensure_map(&dir, &ds, &map, |s| {
                    let _ = log.send(LoadMsg::Log(s.to_owned()));
                })
                .map(Arc::new)
                .map_err(|e| e.to_string()),
            };
            let r = baked.and_then(|b| {
                let def = match &quick {
                    Some(p) => {
                        let _ = tx.send(LoadMsg::Log("GENERATING THE BATTLE".into()));
                        Some(battlegen::generate(p, &ds, &b)?)
                    }
                    None => None,
                };
                if !want_pkg {
                    return Ok((b, None, def));
                }
                let pkg = AuthoringPackage::load(&workflow::map_dir(&dir, &map.id)).map_err(|e| e.to_string())?;
                Ok((b, Some(pkg), def))
            });
            let _ = tx.send(LoadMsg::Done(Box::new(r)));
        });
        self.go(Screen::Loading(Box::new(Loading {
            what,
            map_id,
            lines: vec!["LOADING MAP".into()],
            rx,
            target: Some(target),
            error: None,
        })));
    }

    /// The setup screen with the last setup and the saved configurations.
    fn quick_setup(&self) -> quick::QuickSetup {
        quick::QuickSetup::new(self.data_dir.clone(), self.ds.clone(), userdata::load_setup(), userdata::load_configs())
    }

    fn start_quick(&mut self, p: BattleParams, cached: Option<Arc<BakedMap>>) {
        if self.persist {
            let _ = userdata::save_setup(&p);
        }
        self.suspended = None;
        let what = format!("QUICK BATTLE: {}", p.mission.label());
        self.start_load_with(what, p.map.clone(), Target::Quick, Some(p), cached);
    }

    fn go(&mut self, s: Screen) {
        if matches!(s, Screen::Scenarios(_) | Screen::Maps(_) | Screen::Quick(_)) {
            self.previews.clear();
        }
        self.screen = s;
        self.focus = None;
        self.help = false;
    }

    fn apply_option(&mut self, o: Opt) {
        let s = &mut self.settings;
        match o {
            Opt::Fullscreen => s.fullscreen = !s.fullscreen,
            Opt::Fps => s.next_fps(),
            Opt::Font => s.ttf_font = !s.ttf_font,
            Opt::Pan => s.next_pan(),
            Opt::EdgePan => s.edge_pan = !s.edge_pan,
            Opt::Contours => s.contours = !s.contours,
            Opt::Grid => s.grid = !s.grid,
            Opt::UiScale => s.next_ui_scale(),
            Opt::Volume => s.next_volume(),
            Opt::MenuMusic => s.menu_music = !s.menu_music,
            Opt::MapTheme => {
                s.map_theme = s.map_theme.next();
                crate::style::set_map_theme(s.map_theme);
            }
            Opt::PauseOnMenu => s.pause_on_menu = !s.pause_on_menu,
            Opt::PauseOnReady => s.pause_on_ready = !s.pause_on_ready,
            Opt::AutoPause => s.auto_pause = s.auto_pause.next(),
            Opt::Fratricide => s.fratricide = s.fratricide.next(),
            Opt::PositionLag => s.position_lag = s.position_lag.next(),
            Opt::Keys => {
                let over_pause = matches!(self.overlay, Some(Overlay::Options { over_pause: true }));
                self.overlay = Some(Overlay::Keys(keys::KeysScreen { waiting: None, over_pause }));
                self.focus = None;
                return;
            }
        }
        self.settings_changed();
    }

    fn settings_changed(&mut self) {
        crate::render::set_key_remap(self.settings.keys.clone());
        self.gfx.set_scale(self.settings.ui_scale);
        self.gfx.set_fullscreen(self.settings.fullscreen);
        self.gfx.set_fps(self.settings.fps_cap);
        if self.settings.ttf_font {
            if let Err(e) = self.gfx.load_font(&self.font_path) {
                self.status = format!("FONT NOT LOADED: {e}");
                self.settings.ttf_font = false;
            }
        } else {
            self.gfx.builtin_font();
        }
        if self.persist
            && let Err(e) = self.settings.save()
        {
            self.status = format!("OPTIONS NOT SAVED: {e}");
        }
    }

    /// Leave the current map screen (after any unsaved-changes prompt).
    fn leave(&mut self, to: Leave) {
        self.overlay = None;
        let s = std::mem::replace(&mut self.screen, Screen::Main);
        if let (Screen::Map(ms), Leave::MainMenu) = (s, to)
            && matches!(&ms.mode, mapscreen::Mode::Game { game, .. } if game.ended.is_none())
        {
            self.suspended = Some(ms);
        }
        self.go(Screen::Main);
        if to == Leave::Quit {
            self.quit = true;
        }
    }

    fn request_leave(&mut self, to: Leave) {
        let unsaved = matches!(&self.screen, Screen::Map(ms) if ms.unsaved());
        if unsaved {
            self.overlay = Some(Overlay::Confirm(to));
            self.focus = None;
        } else {
            self.leave(to);
        }
    }

    fn tick(&mut self) -> Result<(), String> {
        // Menu music (TODO V4): on the menu screens only, never over a map.
        let menus = !matches!(self.screen, Screen::Map(_) | Screen::Loading(_));
        let music = sfx::Sfx::ALL.len();
        self.gfx.loop_sound(music, self.settings.menu_music && menus, self.settings.volume * 0.5);
        let mut inp = self.gfx.input();
        if let Some((pos, hold, frame)) = &mut self.script_rclick
            && matches!(self.screen, Screen::Map(_))
        {
            *frame += 1;
            let down_frames = (*hold / 0.1).ceil() as u32 + 1;
            let f = *frame;
            self.script_mouse = Some(*pos);
            inp.frame_time = 0.1;
            inp.right_pressed = f == 3;
            inp.right_down = (3..3 + down_frames).contains(&f);
            inp.right_released = f == 3 + down_frames;
            inp.shift = self.script_shift && f <= 3 + down_frames;
            if f > 3 + down_frames {
                self.script_rclick = None;
            }
        }
        if self.script_rclick.is_none()
            && let Some((pos, frame)) = &mut self.script_click
            && matches!(self.screen, Screen::Map(_))
        {
            *frame += 1;
            let f = *frame;
            self.script_mouse = Some(*pos);
            inp.left_pressed = f == 3;
            inp.left_down = f == 3;
            inp.left_released = f == 4;
            if f > 4 {
                self.script_click = None;
            }
        }
        if let Some(m) = self.script_mouse {
            inp.mouse = m;
        }
        if !matches!(self.screen, Screen::Loading(_))
            && self.script_rclick.is_none()
            && self.script_click.is_none()
            && let Some(Some(k)) = self.script_keys.pop_front()
        {
            inp.pressed.push(k);
            inp.raw.push(k);
            // Scripted keys also type their character (text fields).
            match k {
                Key::Char(c) => inp.typed.push(c),
                Key::Num(n) => inp.typed.push(char::from_digit(u32::from(n), 10).unwrap_or('0')),
                Key::Space => inp.typed.push(' '),
                Key::Minus => inp.typed.push('-'),
                _ => {}
            }
        }
        self.t += inp.frame_time;
        if inp.hit(Key::F(11)) {
            self.apply_option(Opt::Fullscreen);
        }
        if self.help {
            if inp.hit(Key::F(7)) || inp.hit(Key::Escape) || inp.left_pressed {
                self.help = false;
            }
        } else if let Some(db) = &mut self.database {
            if inp.hit(Key::F(7)) {
                self.help = true;
            } else if db.update(&self.ds, &inp) {
                if db.from_pause {
                    self.overlay = Some(Overlay::Pause);
                }
                self.database = None;
                self.focus = None;
            }
        } else if let Some(o) = self.overlay {
            self.overlay_input(o, &inp);
        } else {
            self.screen_input(&inp);
        }
        if let Screen::Map(ms) = &mut self.screen {
            ms.ensure_view(&mut self.gfx, &self.ds);
        }
        let preview_of = match &self.screen {
            Screen::Quick(q) => Some(q.p.map.id.clone()),
            Screen::Scenarios(l) => l.entries.get(l.sel).and_then(|e| e.def.as_ref().ok()).map(|d| d.map.id.clone()),
            Screen::Maps(l) => l.entries.get(l.sel).map(|e| e.map.id.clone()),
            Screen::Operation(o) => Some(o.op.map().id.clone()),
            _ => None,
        };
        if let Some(id) = preview_of {
            let ready = match &self.screen {
                Screen::Quick(q) => q.map_ready(),
                Screen::Operation(o) => o.map_ready(),
                _ => false,
            };
            if ready {
                self.previews.retry(&id);
            }
            self.previews.ensure(&mut self.gfx, &self.data_dir, &id);
        }
        self.last_input = inp;
        self.draw();
        Ok(())
    }

    fn overlay_input(&mut self, o: Overlay, inp: &Input) {
        let screen = inp.screen;
        if let Overlay::Keys(mut k) = o {
            let (close, changed) = k.update(inp, &mut self.settings);
            if changed {
                self.settings_changed();
            }
            self.overlay =
                if close { Some(Overlay::Options { over_pause: k.over_pause }) } else { Some(Overlay::Keys(k)) };
            return;
        }
        let mut b = match o {
            Overlay::Pause => match &self.screen {
                Screen::Map(ms) => menu::pause_buttons(screen, &ms.menu_items()),
                _ => Vec::new(),
            },
            Overlay::Options { .. } => menu::options_buttons(screen, &self.settings),
            Overlay::Confirm(_) => menu::confirm_buttons(screen),
            Overlay::Keys(_) => Vec::new(),
            Overlay::Briefing => menu::briefing_buttons(screen),
        };
        let key = menu::nav(&mut b, &mut self.focus, inp);
        let a = key.or_else(|| hud::clicked(&b, inp.mouse, inp.left_pressed));
        let back = inp.hit(Key::Escape) || inp.hit(Key::F(10));
        match (o, a) {
            (Overlay::Pause, Some(MenuAction::Resume)) | (Overlay::Pause, None) if back || a.is_some() => {
                self.overlay = None;
            }
            (Overlay::Briefing, _) if back || a.is_some() || inp.hit(Key::Enter) => self.overlay = None,
            (Overlay::Pause, Some(MenuAction::Screen(mapscreen::ScreenAction::Briefing))) => {
                self.overlay = Some(Overlay::Briefing);
                self.focus = None;
            }
            (Overlay::Pause, Some(MenuAction::Screen(sa))) => {
                self.overlay = None;
                self.run_screen_action(sa);
            }
            (Overlay::Pause, Some(MenuAction::Options)) => {
                self.overlay = Some(Overlay::Options { over_pause: true });
                self.focus = None;
            }
            (Overlay::Pause, Some(MenuAction::Database)) => {
                self.overlay = None;
                let mut db = database::Database::new(true);
                if let Screen::Map(ms) = &mut self.screen {
                    db.year = ms.game_mut().map(|g| g.scenario.date.0);
                }
                self.database = Some(db);
            }
            (Overlay::Pause, Some(MenuAction::Help)) => {
                self.overlay = None;
                self.help = true;
            }
            (Overlay::Pause, Some(MenuAction::MainMenu)) => self.request_leave(Leave::MainMenu),
            (Overlay::Pause, Some(MenuAction::Quit)) => self.request_leave(Leave::Quit),
            (Overlay::Options { .. }, Some(MenuAction::Opt(opt))) => self.apply_option(opt),
            (Overlay::Options { .. }, Some(MenuAction::Defaults)) => {
                self.settings = Settings::default();
                self.settings_changed();
            }
            (Overlay::Options { over_pause }, Some(MenuAction::Back)) | (Overlay::Options { over_pause }, None)
                if back || a.is_some() =>
            {
                self.overlay = over_pause.then_some(Overlay::Pause);
                self.focus = None;
            }
            (Overlay::Confirm(to), Some(MenuAction::Discard)) => self.leave(to),
            (Overlay::Confirm(_), Some(MenuAction::Back)) | (Overlay::Confirm(_), None) if back || a.is_some() => {
                self.overlay = Some(Overlay::Pause);
                self.focus = None;
            }
            _ => {}
        }
    }

    fn run_screen_action(&mut self, sa: mapscreen::ScreenAction) {
        let Screen::Map(ms) = &mut self.screen else { return };
        let ctx = Ctx { ds: &self.ds, data_dir: &self.data_dir, settings: &self.settings };
        if let Some(r) = ms.act(sa, &ctx) {
            self.handle_request(r);
        }
    }

    fn handle_request(&mut self, r: Request) {
        match r {
            Request::Menu => {
                self.overlay = Some(Overlay::Pause);
                self.focus = None;
            }
            Request::Help => self.help = true,
            Request::VehicleData(id) => self.database = Some(database::Database::vehicle(&self.ds, &id, false)),
            Request::MainMenu => self.request_leave(Leave::MainMenu),
            Request::Quick(p, map) => self.start_quick(*p, Some(map)),
            Request::QuickSetup(p) => {
                let mut q = self.quick_setup();
                q.p = *p;
                self.go(Screen::Quick(Box::new(q)));
            }
            Request::OperationResult(out) => {
                let mut o = operation::OperationScreen::new(self.ds.clone(), self.persist, Some(self.data_dir.clone()));
                o.record(&out);
                self.go(Screen::Operation(Box::new(o)));
            }
            Request::PlayTest | Request::BackToEditor => {
                let Screen::Map(ms) = std::mem::replace(&mut self.screen, Screen::Main) else { return };
                let ctx = Ctx { ds: &self.ds, data_dir: &self.data_dir, settings: &self.settings };
                let ms = if matches!(r, Request::PlayTest) { ms.play_test(&ctx) } else { ms.back_to_editor() };
                self.screen = Screen::Map(Box::new(ms));
            }
        }
    }

    fn screen_input(&mut self, inp: &Input) {
        let screen = inp.screen;
        let back = inp.hit(Key::Escape);
        match &mut self.screen {
            Screen::Title => {
                if !inp.pressed.is_empty() || inp.left_pressed || inp.right_pressed {
                    self.go(Screen::Main);
                }
            }
            Screen::Main => {
                let title = self.suspended.as_ref().map(|s| s.title());
                let mut b = menu::main_buttons(screen, title.as_deref());
                let a =
                    menu::nav(&mut b, &mut self.focus, inp).or_else(|| hud::clicked(&b, inp.mouse, inp.left_pressed));
                match a {
                    Some(MenuAction::Resume) => {
                        if let Some(s) = self.suspended.take() {
                            self.go(Screen::Map(s));
                        }
                    }
                    Some(MenuAction::Play) => self.go(Screen::Scenarios(self.scenario_list(Purpose::Play))),
                    Some(MenuAction::Quick) => self.go(Screen::Quick(Box::new(self.quick_setup()))),
                    Some(MenuAction::Operation) => self.go(Screen::Operation(Box::new(
                        operation::OperationScreen::new(self.ds.clone(), self.persist, Some(self.data_dir.clone())),
                    ))),
                    Some(MenuAction::Workshop) => {
                        let w = workshop::Workshop::new(self.ds.clone(), None, 1987, None);
                        self.go(Screen::Workshop(Box::new(w)));
                    }
                    Some(MenuAction::EditScenario) => self.go(Screen::Scenarios(self.scenario_list(Purpose::Edit))),
                    Some(MenuAction::EditTerrain) => self.go(Screen::Maps(self.map_list())),
                    Some(MenuAction::Database) => self.database = Some(database::Database::opened(&self.ds, false)),
                    Some(MenuAction::Options) => {
                        self.overlay = Some(Overlay::Options { over_pause: false });
                        self.focus = None;
                    }
                    Some(MenuAction::Quit) => self.quit = true,
                    _ => {}
                }
            }
            Screen::Scenarios(l) => {
                menu::list_keys(inp, screen, &mut l.sel, l.entries.len());
                let b = l.buttons(screen);
                let a = hud::clicked(&b, inp.mouse, inp.left_pressed)
                    .or(inp.hit(Key::Enter).then_some(MenuAction::Start))
                    .or(back.then_some(MenuAction::Back));
                match a {
                    Some(MenuAction::Pick(k)) => l.sel = k,
                    Some(MenuAction::Back) => self.go(Screen::Main),
                    Some(MenuAction::Start) => {
                        if let Some(Ok(def)) = l.entries.get(l.sel).map(|e| &e.def) {
                            let (def, purpose) = (def.clone(), l.purpose);
                            let what = def.name.to_uppercase();
                            let map = def.map.clone();
                            let target =
                                if purpose == Purpose::Play { Target::Game(def) } else { Target::ScenarioEditor(def) };
                            if purpose == Purpose::Play {
                                self.suspended = None;
                            }
                            self.start_load(what, map, target);
                        }
                    }
                    _ => {}
                }
            }
            Screen::Maps(l) => {
                menu::list_keys(inp, screen, &mut l.sel, l.entries.len());
                let b = l.buttons(screen);
                let a = hud::clicked(&b, inp.mouse, inp.left_pressed)
                    .or(inp.hit(Key::Enter).then_some(MenuAction::Start))
                    .or(back.then_some(MenuAction::Back));
                match a {
                    Some(MenuAction::Pick(k)) => l.sel = k,
                    Some(MenuAction::Back) => self.go(Screen::Main),
                    Some(MenuAction::Start) => {
                        if let Some(e) = l.entries.get(l.sel) {
                            let map = e.map.clone();
                            self.start_load(format!("MAP {}", map.id.to_uppercase()), map, Target::TerrainEditor);
                        }
                    }
                    _ => {}
                }
            }
            Screen::Loading(ld) => {
                if ld.error.is_some() {
                    if back || inp.hit(Key::Enter) || inp.left_pressed {
                        self.go(Screen::Main);
                    }
                    return;
                }
                let mut done = None;
                loop {
                    match ld.rx.try_recv() {
                        Ok(LoadMsg::Log(s)) => ld.lines.push(s),
                        Ok(LoadMsg::Done(r)) => {
                            done = Some(*r);
                            break;
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            done = Some(Err("loader thread stopped".into()));
                            break;
                        }
                    }
                }
                let Some(r) = done else { return };
                let target = ld.target.take().expect("target until done");
                let map_id = ld.map_id.clone();
                let ctx = Ctx { ds: &self.ds, data_dir: &self.data_dir, settings: &self.settings };
                let opened = r.and_then(|(map, pkg, def)| {
                    Ok(match (target, pkg) {
                        (Target::Game(def), _) => MapScreen::game(map, def, &ctx)?,
                        (Target::Quick, _) => MapScreen::game(map, def.ok_or("NO BATTLE GENERATED")?, &ctx)?,
                        (Target::ScenarioEditor(def), _) => MapScreen::scenario_editor(map, def, &ctx),
                        (Target::TerrainEditor, Some(pkg)) => MapScreen::terrain_editor(map_id, map, pkg, &ctx),
                        (Target::TerrainEditor, None) => return Err("no authoring package".into()),
                    })
                });
                match opened {
                    Ok(ms) => {
                        let brief = ms.is_operation();
                        self.go(Screen::Map(Box::new(ms)));
                        if brief {
                            self.overlay = Some(Overlay::Briefing);
                        }
                    }
                    Err(e) => ld.error = Some(e.to_uppercase()),
                }
            }
            Screen::Map(ms) => {
                let ctx = Ctx { ds: &self.ds, data_dir: &self.data_dir, settings: &self.settings };
                if let Some(r) = ms.update(inp, &mut self.gfx, &ctx) {
                    self.handle_request(r);
                }
            }
            Screen::Quick(q) => match q.update(inp) {
                Some(quick::Request::Back) => {
                    if self.persist {
                        let _ = userdata::save_setup(&q.p);
                    }
                    self.go(Screen::Main);
                }
                Some(quick::Request::Start(p, map)) => self.start_quick(*p, map),
                Some(quick::Request::Workshop(at)) => {
                    let base = at.or(Some(0)).and_then(|k| q.p.player.platoons.get(k)).and_then(|pk| {
                        pk.vehicle.clone().or_else(|| {
                            let o = self.ds.orbat(&q.p.player.doctrine)?;
                            battlegen::forces::vehicle_for(o.template(&pk.template)?, q.p.player_year(), &self.ds)
                        })
                    });
                    let w = workshop::Workshop::new(self.ds.clone(), base, q.p.player_year(), at);
                    let Screen::Quick(q) = std::mem::replace(&mut self.screen, Screen::Main) else { return };
                    self.quick_stash = Some(q);
                    self.go(Screen::Workshop(Box::new(w)));
                }
                None => {}
            },
            Screen::Operation(o) => match o.update(inp) {
                Some(operation::Request::Back) => self.go(Screen::Main),
                Some(operation::Request::Start(p)) => {
                    self.suspended = None;
                    let what = format!("OPERATION, BATTLE {}: {}", p.operation.unwrap_or(1), p.mission.label());
                    self.start_load_with(what, p.map.clone(), Target::Quick, Some(*p), None);
                }
                None => {}
            },
            Screen::Workshop(w) => {
                if let Some(r) = w.update(inp) {
                    let Some(mut q) = self.quick_stash.take() else {
                        self.go(Screen::Main);
                        return;
                    };
                    q.configs = userdata::load_configs();
                    if let workshop::Request::Use(cfg, Some(k)) = r {
                        q.field_config(&self.ds, &cfg, k);
                    }
                    self.go(Screen::Quick(q));
                }
            }
        }
    }

    fn draw(&mut self) {
        let inp = &self.last_input;
        let (screen, mouse) = (inp.screen, inp.mouse);
        let (bd, t, ds) = (&self.backdrop, self.t, &self.ds);
        let previews = &self.previews;
        let (sc, overlay, help, settings, status) =
            (&self.screen, self.overlay, self.help, &self.settings, &self.status);
        let suspended = self.suspended.as_ref().map(|s| s.title());
        let focus = self.focus;
        let db = self.database.as_ref();
        let focused = |mut b: Vec<hud::Button<MenuAction>>| {
            for (k, x) in b.iter_mut().enumerate() {
                x.focused = Some(k) == focus;
            }
            b
        };
        self.gfx.frame(|f| {
            let mut help_lines: &[&str] = MENU_HELP;
            match sc {
                Screen::Title => menu::draw_title(f, bd, screen, t),
                Screen::Main if db.is_some() => {}
                Screen::Main => {
                    menu::draw_main(f, bd, screen, status);
                    if overlay.is_none() && db.is_none() {
                        menu::draw_buttons(
                            f,
                            &focused(menu::main_buttons(screen, suspended.as_deref())),
                            mouse,
                            screen,
                        );
                    }
                }
                Screen::Scenarios(l) => {
                    l.draw(f, bd, screen, previews);
                    menu::draw_buttons(f, &l.buttons(screen), mouse, screen);
                }
                Screen::Maps(l) => {
                    l.draw(f, bd, screen, previews);
                    menu::draw_buttons(f, &l.buttons(screen), mouse, screen);
                }
                Screen::Loading(ld) => {
                    menu::draw_loading(f, bd, screen, &ld.what, &ld.lines, ld.error.as_deref(), t);
                }
                Screen::Map(ms) => {
                    ms.draw(f, inp, ds);
                    help_lines = ms.help_lines();
                }
                Screen::Quick(q) => q.draw(f, bd, inp, previews),
                Screen::Workshop(w) => w.draw(f, bd, inp),
                Screen::Operation(o) => o.draw(f, bd, inp, &self.previews),
            }
            match overlay {
                Some(Overlay::Pause) => {
                    if let Screen::Map(ms) = sc {
                        let items = ms.menu_items();
                        menu::draw_pause(f, screen, &ms.title(), items.len());
                        menu::draw_buttons(f, &focused(menu::pause_buttons(screen, &items)), mouse, screen);
                    }
                }
                Some(Overlay::Options { .. }) => {
                    let note = Settings::path().map_or("OPTIONS ARE NOT SAVED (NO CONFIG DIRECTORY)".into(), |p| {
                        format!("FILE {}", p.display())
                    });
                    menu::draw_options(f, screen, &note);
                    menu::draw_buttons(f, &focused(menu::options_buttons(screen, settings)), mouse, screen);
                }
                Some(Overlay::Keys(k)) => k.draw(f, inp, settings),
                Some(Overlay::Briefing) => {
                    if let Screen::Map(ms) = sc
                        && let Some((title, text)) = ms.briefing()
                    {
                        menu::draw_briefing(f, screen, &title, &text);
                        menu::draw_buttons(f, &focused(menu::briefing_buttons(screen)), mouse, screen);
                    }
                }
                Some(Overlay::Confirm(_)) => {
                    menu::draw_confirm(f, screen);
                    menu::draw_buttons(f, &focused(menu::confirm_buttons(screen)), mouse, screen);
                }
                None => {}
            }
            if let Some(db) = db {
                db.draw(f, bd, ds, inp, matches!(sc, Screen::Map(_)));
                help_lines = DATABASE_HELP;
            }
            if help {
                mapscreen::help_overlay(f, screen, help_lines);
            }
        });
    }
}

const DATABASE_HELP: &[&str] = &[
    "DATABASE  LEFT / RIGHT OR 1-5 TAB   UP / DOWN ENTRY   WHEEL, PGUP / PGDN SCROLL   ESC BACK",
    "          HOVER A VALUE: SOURCE, CONFIDENCE AND NOTES (CALC = DERIVED WITH THE SIM'S FORMULAS)",
];

const MENU_HELP: &[&str] =
    &["MENUS    UP / DOWN SELECT   ENTER OPEN   ESC BACK   MOUSE: HOVER AND CLICK", "ANYWHERE F11 FULLSCREEN"];

/// `--order`, `--bp`, `--pl`, `--plan`, `--select`/`--press`, `--advance`/`--code-word`,
/// `--save-replay`, `--aar`.
fn script(g: &mut Game, o: &Opts) -> Result<(), String> {
    for (kind, cs, n) in &o.orders {
        let platoon = g.picture().platoons.iter().find(|p| &p.callsign == cs).map(|p| p.id);
        match (kind.as_str(), platoon, n.as_slice()) {
            ("--bp", Some(p), [x, y, deg]) => {
                g.sel_platoon = Some(p);
                g.issue_bp([*x, *y], deg.to_radians());
            }
            ("--pl", _, pts) if pts.len() >= 4 && pts.len() % 2 == 0 => {
                g.add_phase_line(pts.chunks(2).map(|c| [c[0], c[1]]).collect());
            }
            // `--order <platoon>:x,y[,x,y..]`: checkpoints, then the destination.
            ("--order", Some(p), pts) if pts.len() >= 2 && pts.len() % 2 == 0 => {
                let mut pts: Vec<[f64; 2]> = pts.chunks(2).map(|c| [c[0], c[1]]).collect();
                let dest = pts.pop().expect("non-empty");
                g.sel_platoon = Some(p);
                g.issue_move(pts, dest);
            }
            ("--order", None, [x, y]) => {
                let id =
                    g.picture().own.iter().find(|u| &u.callsign == cs).map(|u| u.id).ok_or(format!("no unit {cs}"))?;
                g.order_move(id, [*x, *y]);
            }
            _ => return Err(format!("bad {kind} {cs}:{n:?}")),
        }
    }
    // `--select <platoon> --press F,W,T,H,S`: command-card keys, before `--advance`.
    // `--select <platoon or vehicle callsign>`.
    // `--select 1+2` selects platoon 1 and adds 2 (Shift+click).
    if let Some(sel) = &o.select {
        let mut names = sel.split('+');
        let cs = names.next().unwrap_or("").to_string();
        let cs = &cs;
        for extra in names {
            if let Some(p) = g.picture().platoons.iter().find(|p| p.callsign == extra).map(|p| p.id) {
                g.add_follower(p);
            }
        }
        g.sel_platoon = g.picture().platoons.iter().find(|p| &p.callsign == cs).map(|p| p.id);
        g.also_of = g.sel_platoon;
        g.sel_unit = match g.sel_platoon {
            Some(p) => g.picture().platoon(p).and_then(|v| v.members.first().copied()),
            None => g.picture().own.iter().find(|u| &u.callsign == cs).map(|u| u.id),
        };
    }
    if let Some(keys) = &o.press {
        for k in keys.split(',').map(str::trim) {
            match k {
                "F" => g.press(Cmd::Formation),
                "W" => g.press(Cmd::Weapons),
                "T" => g.press(Cmd::Technique),
                "H" => g.press(Cmd::Halt),
                "S" => g.press(Cmd::Speed),
                "Z" => g.press(Cmd::Smoke),
                "E" => g.press(Cmd::EngineSmoke),
                "X" => g.press(Cmd::BreakContact),
                "R" => g.press(Cmd::Resupply),
                "D" => g.press(Cmd::Reverse),
                "K" => g.press(Cmd::Contingency),
                "Q" => g.press(Cmd::Ammo),
                "U" => g.press(Cmd::Dismount),
                // Air support request tool (SHIFT+Y), its mark and danger close ([ and ]).
                "AIR" => g.press(Cmd::Air),
                "MARK" => g.press(Cmd::RadiusDown),
                "DANGER" => g.press(Cmd::RadiusUp),
                _ => {}
            }
        }
    }
    for (cs, spec) in &o.plans {
        let p =
            g.picture().platoons.iter().find(|p| &p.callsign == cs).map(|p| p.id).ok_or(format!("no platoon {cs}"))?;
        let plan = match spec.strip_prefix('@') {
            Some(path) => {
                let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
                sim_data::ron_options().from_str::<sim::view::Plan>(&text).map_err(|e| format!("{path}: {e}"))?
            }
            None => {
                let n: Vec<f64> = spec
                    .split(',')
                    .map(|x| x.trim().parse::<f64>().map_err(|_| format!("bad --plan {spec}")))
                    .collect::<Result<_, _>>()?;
                if n.is_empty() || !n.len().is_multiple_of(2) {
                    return Err(format!("bad --plan {spec}"));
                }
                let steps = n.chunks(2).enumerate().map(|(i, c)| sim::view::PlanStep::new(i as u16 + 1, [c[0], c[1]]));
                sim::view::Plan { steps: steps.collect() }
            }
        };
        g.sel_platoon = Some(p);
        g.sel_unit = g.picture().platoon(p).and_then(|v| v.members.first().copied());
        g.edit_plan(p, plan, !o.plan_draft);
    }
    for step in &o.timeline {
        match step {
            Step::Advance(s) => {
                g.execute();
                g.advance_ticks((s * sim::TICK_HZ as f64) as u32);
            }
            Step::CodeWord(name) => {
                let w = g.code_word_index(name).ok_or(format!("no code word {name}"))?;
                g.execute();
                g.act_now(game::GameAction::CodeWord(w));
            }
            Step::Air(asset, at) => {
                g.execute();
                g.request_air_at(*asset, *at);
            }
        }
    }
    if let Some(path) = &o.save_replay {
        std::fs::write(path, sim::Replay::record(&g.sim).to_ron()).map_err(|e| format!("{path}: {e}"))?;
    }
    if o.aar {
        g.open_aar();
    }
    Ok(())
}
