//! Map screens: the game, the terrain editor and the scenario editor (DESIGN.md §10.4). Each
//! owns its map, view and camera and has its own top bar and help; the app (main.rs) switches
//! between them and the menu screens. Esc (or F10) asks the app for the screen menu.

use std::path::Path;
use std::sync::Arc;

use sim_data::DataSet;
use terragen::workflow;
use terrain::{AuthoringPackage, BakedMap};

use crate::editor::{self, BakeEvent, BakeQueue, Editor};
use crate::game::{Game, GameAction};
use crate::hud::{self, Button, Look, Rect};
use crate::render::{Frame, Gfx, Input, Key, P2, Rgba};
use crate::scenedit::{EdAction, ScenarioEditor};
use crate::settings::Settings;
use crate::style;
use crate::view::{BaseLayer, Camera, MapView, Minimap, build_layer};
use crate::{format, render};

/// What the app lends a map screen each frame.
pub struct Ctx<'a> {
    pub ds: &'a Arc<DataSet>,
    pub data_dir: &'a Path,
    pub settings: &'a Settings,
}

/// Top-bar, end-of-mission and screen-menu actions of a map screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenAction {
    Layer(BaseLayer),
    Contours,
    Grid,
    /// WRECKS layer after the battle (M10).
    Wrecks,
    Help,
    Menu,
    Bake,
    Save,
    PlayTest,
    BackToEditor,
    Restart,
    Aar,
    MainMenu,
    CloseEnd,
    /// Quick battle: the same setup with the next seed.
    NewSeed,
    /// Quick battle: back to the setup screen.
    Setup,
    /// Operation battle (TODO V1): hand the result back to the operation.
    Operation,
    /// Show the scenario's briefing again (handled by the app as an overlay).
    Briefing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clicked {
    Screen(ScreenAction),
    Game(GameAction),
    Scenario(EdAction),
}

/// Every button of a map screen: top bar and end panel, game card and panels, scenario editor
/// panel.
struct Buttons {
    screen: Vec<Button<ScreenAction>>,
    game: Vec<Button<GameAction>>,
    scenario: Vec<Button<EdAction>>,
}

/// What a map screen asks the app to do.
#[derive(Debug, Clone)]
pub enum Request {
    Menu,
    Help,
    /// DATABASE on this vehicle type (the game's selected-vehicle card).
    VehicleData(String),
    MainMenu,
    /// Scenario editor → game on the edited scenario.
    PlayTest,
    /// Play test → back to the scenario editor.
    BackToEditor,
    /// A new quick battle from this setup, on this map.
    Quick(Box<sim_data::BattleParams>, Arc<BakedMap>),
    /// The quick-battle setup screen with this setup.
    QuickSetup(Box<sim_data::BattleParams>),
    /// An operation battle ended (TODO V1): the condition of each of the side's vehicles in
    /// placement order, whether it won, and the enemy's losses.
    OperationResult(Box<crate::operation::Outcome>),
}

/// Background re-bake result: the baked map plus the image of the layer that was on screen.
pub struct Baked {
    map: BakedMap,
    base: BaseLayer,
    img: Vec<u8>,
}

pub enum Mode {
    Game {
        game: Box<Game>,
        /// The scenario editor this play test was started from.
        from_editor: Option<Box<ScenarioEditor>>,
        /// The end-of-mission panel was closed (keep looking at the map).
        end_closed: bool,
    },
    Terrain {
        editor: Box<Editor>,
        /// Bakes run on a worker thread so the editor stays responsive.
        bake: BakeQueue<Baked>,
    },
    Scenario {
        editor: Box<ScenarioEditor>,
    },
}

pub struct MapScreen {
    pub map_id: String,
    pub map: Arc<BakedMap>,
    /// Holds textures: the app drops screens before the window (field order in `App`).
    pub view: MapView,
    pub cam: Camera,
    pub mode: Mode,
    /// Fit the map to the free area on the first frame, when the window size is known.
    pub fit_pending: bool,
    /// Cells live brush previews wrote into `map` since its bake (incremental re-bake).
    previewed: Vec<terrain::shade::CellRect>,
}

fn traffic_class(def: &sim_data::ScenarioDef) -> String {
    def.sides.first().and_then(|s| s.units.first()).map_or("m1a1".to_owned(), |u| u.vehicle.clone())
}

impl MapScreen {
    fn new(map_id: String, map: Arc<BakedMap>, class: &str, mode: Mode, settings: &Settings) -> Self {
        let mut view = MapView::new(&map, class);
        view.contours = settings.contours;
        view.grid = settings.grid;
        let mut cam = Camera { centre: [0.0, 0.0], mpp: 1.0, screen: [1600.0, 900.0] };
        cam.fit(map.manifest.width_m(), map.manifest.height_m());
        Self { map_id, map, view, cam, mode, fit_pending: false, previewed: Vec::new() }
    }

    pub fn game(map: Arc<BakedMap>, def: sim_data::ScenarioDef, ctx: &Ctx) -> Result<Self, String> {
        let (id, class) = (def.map.id.clone(), traffic_class(&def));
        let mut def = def;
        ctx.settings.apply_realism(&mut def);
        let game = Box::new(Game::new(def, ctx.ds.clone(), map.clone())?);
        let mode = Mode::Game { game, from_editor: None, end_closed: false };
        let mut ms = Self::new(id, map, &class, mode, ctx.settings);
        ms.fit_pending = true;
        Ok(ms)
    }

    /// A saved battle, re-simulated from its replay and opened in the AAR (TODO J6). The
    /// scenario is played as recorded: the options' realism settings are not applied.
    pub fn replay(
        map: Arc<BakedMap>,
        def: sim_data::ScenarioDef,
        replay: &sim::Replay,
        ctx: &Ctx,
    ) -> Result<Self, String> {
        let (id, class) = (def.map.id.clone(), traffic_class(&def));
        let game = Box::new(Game::from_replay(replay, def, ctx.ds.clone(), map.clone())?);
        let mode = Mode::Game { game, from_editor: None, end_closed: true };
        let mut ms = Self::new(id, map, &class, mode, ctx.settings);
        ms.fit_pending = true;
        Ok(ms)
    }

    pub fn scenario_editor(map: Arc<BakedMap>, def: sim_data::ScenarioDef, ctx: &Ctx) -> Self {
        let (id, class) = (def.map.id.clone(), traffic_class(&def));
        let editor = Box::new(ScenarioEditor::new(def, ctx.ds));
        Self::new(id, map, &class, Mode::Scenario { editor }, ctx.settings)
    }

    pub fn terrain_editor(map_id: String, map: Arc<BakedMap>, pkg: AuthoringPackage, ctx: &Ctx) -> Self {
        let class = ctx.ds.vehicles.first().map_or("m1a1".to_owned(), |v| v.id.clone());
        let mode = Mode::Terrain { editor: Box::new(Editor::new(pkg)), bake: BakeQueue::default() };
        Self::new(map_id, map, &class, mode, ctx.settings)
    }

    pub fn game_mut(&mut self) -> Option<&mut Game> {
        match &mut self.mode {
            Mode::Game { game, .. } => Some(game.as_mut()),
            _ => None,
        }
    }

    /// The game's scenario name and briefing (Esc menu BRIEFING, the start of an operation
    /// battle; playtest 2026-12-09 H3).
    pub fn briefing(&self) -> Option<(String, String)> {
        match &self.mode {
            Mode::Game { game, .. } => Some((
                game.scenario.name.to_uppercase(),
                game.scenario.briefing.clone().unwrap_or_else(|| "NO BRIEFING FOR THIS SCENARIO.".into()),
            )),
            _ => None,
        }
    }

    /// An operation battle: its briefing opens with the map.
    pub fn is_operation(&self) -> bool {
        matches!(&self.mode, Mode::Game { game, .. } if game.scenario.generated.as_ref().is_some_and(|g| g.operation.is_some()))
    }

    /// Screen title (top bar, menus).
    pub fn title(&self) -> String {
        match &self.mode {
            Mode::Game { game, .. } => game.scenario.name.to_uppercase(),
            Mode::Terrain { .. } => format!("TERRAIN EDITOR: MAP {}", self.map_id.to_uppercase()),
            Mode::Scenario { editor } => format!("SCENARIO EDITOR: {}", editor.def.name.to_uppercase()),
        }
    }

    /// Edits that leaving the screen would lose.
    pub fn unsaved(&self) -> bool {
        match &self.mode {
            Mode::Game { from_editor, .. } => from_editor.as_ref().is_some_and(|e| e.unsaved),
            Mode::Terrain { editor, .. } => editor.unsaved,
            Mode::Scenario { editor } => editor.unsaved,
        }
    }

    /// Entries of the screen menu (Esc), after RESUME and before OPTIONS / MAIN MENU / QUIT.
    pub fn menu_items(&self) -> Vec<(&'static str, ScreenAction, &'static str)> {
        match &self.mode {
            Mode::Game { game, from_editor, .. } => {
                let mut v = vec![
                    ("BRIEFING", ScreenAction::Briefing, ""),
                    ("AFTER-ACTION REVIEW", ScreenAction::Aar, "F8"),
                    ("RESTART SCENARIO", ScreenAction::Restart, ""),
                ];
                if game.aar.is_some() {
                    v[1].0 = "CLOSE AFTER-ACTION REVIEW";
                }
                if from_editor.is_some() {
                    v.push(("BACK TO SCENARIO EDITOR", ScreenAction::BackToEditor, "F9"));
                }
                v
            }
            Mode::Terrain { .. } => {
                vec![("SAVE MAP", ScreenAction::Save, "CTRL+S"), ("BAKE NOW", ScreenAction::Bake, "B")]
            }
            Mode::Scenario { .. } => {
                vec![("SAVE SCENARIO", ScreenAction::Save, "CTRL+S"), ("PLAY TEST", ScreenAction::PlayTest, "F9")]
            }
        }
    }

    /// Scenario editor → play test (the editor is kept for the way back). If the scenario
    /// cannot start, the editor stays and shows why.
    pub fn play_test(self, ctx: &Ctx) -> Self {
        let Self { map_id, map, view, cam, mode, .. } = self;
        let Mode::Scenario { mut editor } = mode else {
            return Self { map_id, map, view, cam, mode, fit_pending: false, previewed: Vec::new() };
        };
        let mut def = editor.def.clone();
        ctx.settings.apply_realism(&mut def);
        let mode = match Game::new(def, ctx.ds.clone(), map.clone()) {
            Ok(mut g) => {
                g.radio("PLAY TEST. F9 RETURNS TO THE SCENARIO EDITOR.".into());
                Mode::Game { game: Box::new(g), from_editor: Some(editor), end_closed: false }
            }
            Err(e) => {
                editor.status = format!("CANNOT START: {e}");
                Mode::Scenario { editor }
            }
        };
        Self { map_id, map, view, cam, mode, fit_pending: false, previewed: Vec::new() }
    }

    /// Play test → scenario editor.
    pub fn back_to_editor(self) -> Self {
        let Self { map_id, map, mut view, cam, mode, .. } = self;
        let mode = match mode {
            Mode::Game { from_editor: Some(editor), .. } => Mode::Scenario { editor },
            m => m,
        };
        view.overlay = None;
        Self { map_id, map, view, cam, mode, fit_pending: false, previewed: Vec::new() }
    }

    /// Esc would cancel something on this screen rather than open the menu.
    fn esc_in_use(&self) -> bool {
        match &self.mode {
            Mode::Game { game, .. } => game.esc_in_use(),
            Mode::Terrain { editor, .. } => editor.busy(),
            Mode::Scenario { .. } => false,
        }
    }

    /// Minimap (game mode only, not in the after-action review).
    fn minimap(&self, screen: P2) -> Option<Minimap> {
        match &self.mode {
            Mode::Game { game, .. } if game.aar.is_none() => Some(Minimap::new(
                hud::minimap_frame(screen),
                self.map.manifest.width_m(),
                self.map.manifest.height_m(),
            )),
            _ => None,
        }
    }

    /// End-of-mission panel frame, if it is showing.
    fn end_panel(&self, screen: P2) -> Option<Rect> {
        match &self.mode {
            Mode::Game { game, end_closed: false, .. } if game.ended.is_some() && game.aar.is_none() => {
                // Quick battles add the score summary and their own buttons (plan QB §6).
                let (w, h) = if game.scenario.generated.is_some() { (760.0, 200.0) } else { (600.0, 120.0) };
                Some(Rect::new((screen[0] - w) / 2.0, hud::TOP_H + 90.0, w, h))
            }
            _ => None,
        }
    }

    /// Top-bar and panel buttons of the screen, and every game-mode button.
    fn buttons(&self, screen: P2, ds: &DataSet) -> Buttons {
        let z = Rect::new(0.0, 0.0, 0.0, 0.0);
        let b = |l: &str, a: ScreenAction| Button::new(z, Look::Bar, l, a);
        let base = self.view.base;
        let mut items = vec![
            b("RELIEF", ScreenAction::Layer(BaseLayer::Tactical))
                .key("F1")
                .tip("BASE MAP: SHADED RELIEF AND LAND COVER")
                .active(base == BaseLayer::Tactical),
            b("SLOPE", ScreenAction::Layer(BaseLayer::Slope))
                .key("F2")
                .tip("BASE MAP: SLOPE")
                .active(base == BaseLayer::Slope),
            b("GO/NO-GO", ScreenAction::Layer(BaseLayer::Trafficability))
                .key("F3")
                .tip("BASE MAP: TRAFFICABILITY FOR THE FIRST VEHICLE TYPE")
                .active(base == BaseLayer::Trafficability),
            b("COVER", ScreenAction::Layer(BaseLayer::LandCover))
                .key("F4")
                .tip("BASE MAP: LAND COVER CLASSES")
                .active(base == BaseLayer::LandCover),
            b("CONTOURS", ScreenAction::Contours).key("F5").tip("CONTOUR LINES").active(self.view.contours),
            b("GRID", ScreenAction::Grid).key("F6").tip("1 KM GRID").active(self.view.grid),
        ];
        // WRECKS layer once the battle is over (playtest 2026-12-09 M10).
        if let Mode::Game { game, .. } = &self.mode
            && game.ended.is_some()
            && game.aar.is_none()
        {
            items.push(
                b("WRECKS", ScreenAction::Wrecks)
                    .tip("AFTER THE BATTLE: WRECKS AND LAST-SEEN CONTACTS FROM YOUR SIDE'S REPORTS")
                    .active(game.show_wrecks),
            );
        }
        match &self.mode {
            Mode::Game { from_editor: Some(_), .. } => {
                items.push(b("EDITOR", ScreenAction::BackToEditor).key("F9").tip("BACK TO THE SCENARIO EDITOR"));
            }
            Mode::Game { .. } => {}
            Mode::Terrain { editor, .. } => {
                items.push(b("BAKE", ScreenAction::Bake).key("B").tip("RE-BAKE THE MAP NOW (ALSO AUTOMATIC)"));
                items.push(
                    b("SAVE", ScreenAction::Save)
                        .key("CTRL+S")
                        .tip("SAVE THE AUTHORING PACKAGE AND THE BAKE")
                        .active(editor.unsaved),
                );
            }
            Mode::Scenario { editor } => {
                items.push(
                    b("SAVE", ScreenAction::Save)
                        .key("CTRL+S")
                        .tip("SAVE AS DATA/SCENARIOS/<ID>-CUSTOM.RON")
                        .active(editor.unsaved),
                );
                items.push(b("PLAY TEST", ScreenAction::PlayTest).key("F9").tip("PLAY THE EDITED SCENARIO"));
            }
        }
        items.push(b("HELP", ScreenAction::Help).key("F7").tip("KEYBOARD AND MOUSE REFERENCE"));
        items.push(b("MENU", ScreenAction::Menu).key("ESC").tip("MENU: OPTIONS, MAIN MENU, QUIT"));
        let x = screen[0] - hud::bar_width(&items) - 6.0;
        let mut out = Vec::new();
        hud::bar_row(&mut out, x, items);
        if let Some(p) = self.end_panel(screen) {
            let quick = matches!(&self.mode, Mode::Game { game, .. } if game.scenario.generated.is_some());
            let operation = matches!(&self.mode, Mode::Game { game, .. }
                if game.scenario.generated.as_ref().is_some_and(|p| p.operation.is_some()));
            let labels: Vec<(&str, ScreenAction, &'static str)> = if operation {
                vec![
                    ("AFTER-ACTION REVIEW", ScreenAction::Aar, "F8"),
                    ("CONTINUE OPERATION", ScreenAction::Operation, ""),
                    ("CLOSE", ScreenAction::CloseEnd, ""),
                ]
            } else if quick {
                vec![
                    ("AFTER-ACTION REVIEW", ScreenAction::Aar, "F8"),
                    ("REMATCH", ScreenAction::Restart, ""),
                    ("NEW SEED", ScreenAction::NewSeed, ""),
                    ("SETUP", ScreenAction::Setup, ""),
                    ("CLOSE", ScreenAction::CloseEnd, ""),
                ]
            } else {
                vec![
                    ("AFTER-ACTION REVIEW", ScreenAction::Aar, "F8"),
                    ("RESTART", ScreenAction::Restart, ""),
                    ("MAIN MENU", ScreenAction::MainMenu, ""),
                    ("CLOSE", ScreenAction::CloseEnd, ""),
                ]
            };
            let n = labels.len() as f32;
            let (gap, bw) = (8.0, (p.w - 40.0 - (n - 1.0) * 8.0) / n);
            for (k, (l, a, key)) in labels.into_iter().enumerate() {
                let r = Rect::new(p.x + 20.0 + k as f32 * (bw + gap), p.y + p.h - 44.0, bw, 28.0);
                out.push(Button::new(r, Look::Bar, l, a).key(key));
            }
        }
        let game = match &self.mode {
            Mode::Game { game, .. } => game.buttons(screen),
            _ => Vec::new(),
        };
        let scenario = match &self.mode {
            Mode::Scenario { editor } => editor.buttons(ds),
            _ => Vec::new(),
        };
        Buttons { screen: out, game, scenario }
    }

    pub fn help_lines(&self) -> &'static [&'static str] {
        const MAP: &str = "MAP      WHEEL ZOOM   MMB DRAG / ARROWS PAN   F1-F4 BASE MAP  F5 CONTOURS  F6 GRID";
        match &self.mode {
            Mode::Game { .. } => &[
                "RIGHT CLICK GIVES ORDERS. SHIFT ADDS TO THEM. LEFT CLICK PICKS AND DRAGS. ESC BACKS OUT. ENTER SENDS.",
                "EVERY BUTTON SHOWS ITS HOTKEY; HOVER FOR WHO IT ORDERS AND WHEN.   ESC / F10 MENU",
                MAP,
                "         CLICK/DRAG MINIMAP TO MOVE",
                "SELECT   LMB PLATOON (CTRL: SINGLE TANK)  DRAG A BOX  SHIFT+1-9 GROUP (CTRL+SHIFT+1-9 SETS)  TAB NEXT",
                "         SINGLE TANK: STATUS CARD   I VEHICLE DATA (DATABASE)",
                "ORDERS   RMB MOVE HERE   SHIFT+RMB ADD A CHECKPOINT (RELEASE SHIFT TO SEND)   HOLD RMB: CONTEXT MENU",
                "         M MOVE  H HALT / RESUME  B BATTLE POSITION ([ ] RADIUS)  A ENGAGE  D REVERSE  X BREAK CONTACT  Z SMOKE",
                "         U DISMOUNT / MOUNT (CARRIER PLATOON OR ITS DISMOUNTS; RMB A BUILDING WITH SQUADS SELECTED: OCCUPY)  O RECOVER",
                "POSTURE  F FORMATION  T TECHNIQUE  S SPEED  W WEAPONS  C ON CONTACT  Q AMMO  E ENGINE SMOKE (LISTS: 1-9 OR ENTER)",
                "         WITH A CHECKPOINT SELECTED A POSTURE PICK SETS THAT LEG; OTHERWISE IT ORDERS THE SELECTION NOW",
                "PLAN     P CHECKPOINT PLAN: LMB ADDS CPS, DRAG A CP, RMB A CP / LEG FOR ITS SETTINGS   , . PREV / NEXT CP   DEL",
                "KEYBOARD CTRL+ARROWS MOVE A CURSOR (SHIFT: 500 M) WHILE A PLACEMENT TOOL IS ACTIVE, CTRL+SPACE PLACES IT",
                "DRAFT    ENTER SEND   ESC STEPS BACK (A DRAFT WAITS)   CTRL+Z / CTRL+Y UNDO / REDO   CTRL+1-9 CODE WORD",
                "FIRES    N SMOKE ROUND  Y CALL FIRE  J ADJUST FIRE  R RESUPPLY   K TIMING OF THE NEXT ORDER   V VIEWSHED  L LOS",
                "AIR      SHIFT+Y REQUEST AIR ([ MARK, ] DANGER CLOSE, TAB NEXT ASSET)  SHIFT+X ABORT  SHIFT+R RETURN TO BASE",
                "STAFF    G GRAPHICS LIST (PHASE LINE / OBJECTIVE / TRP)   SPACE PAUSE  1-4 SPEED   ENTER EXECUTE (PLANNING)",
                "         F8 AFTER-ACTION REVIEW (CTRL+R SAVE REPLAY)   F9 BACK TO THE SCENARIO EDITOR (PLAY TEST)",
                "TYPED    / ORDER LINE: <PLATOON> MOVE TO <GRID> [IN <FORMATION>] | OCCUPY <GRID> FACING <DIR> | HALT | RESUME |",
                "         WEAPONS HOLD/TIGHT/FREE | SMOKE | BREAK CONTACT | (DIS)MOUNT | FORMATION <F> | RESUPPLY;",
                "         <BATTERY> FIRE [HE|SMOKE] <GRID> [VOLLEYS]; CODE WORD <WORD>",
            ],
            Mode::Terrain { .. } => &[
                "TERRAIN EDITOR: EDITS THE AUTHORING PACKAGE; THE MAP RE-BAKES IN THE BACKGROUND.   ESC / F10 MENU",
                "",
                MAP,
                "BRUSHES  1 RAISE  2 LOWER  3 SMOOTH  4 FLATTEN   LMB PAINT   [ ] RADIUS   - = RATE",
                "DRAW     5 RIVER  6 ROAD  7 FOREST: LMB POINTS, ENTER FINISH, BKSP UNDO POINT, ESC CANCEL",
                "         8 BUILDING: LMB CENTRE, LMB END OF LONG AXIS   DEL DELETE FEATURE UNDER CURSOR",
                "         9 BRIDGE: LMB ONE END, LMB THE OTHER, - = LOAD CLASS (MLC)   0 SETTLEMENT: LMB POLYGON, ENTER FILLS IT",
                "                   WITH STREETS AND BLOCKS (REPLACES WHAT THE AREA HELD)",
                "EDIT     CTRL+Z / CTRL+Y UNDO / REDO   B BAKE NOW   CTRL+S SAVE",
                "",
                "SCENARIOS ON THIS MAP LOAD THE SAVED MAP THE NEXT TIME THEY START.",
            ],
            Mode::Scenario { .. } => &[
                "SCENARIO EDITOR: UNITS, OBJECTIVES, TEXT, DATE, WEATHER, FIRES, VICTORY, OBSTACLES, JAMMERS, LOGISTICS, AI.   ESC / F10 MENU",
                "",
                MAP,
                "PANEL    1-9, 0 PAGES (UNITS, TIME/WX, FIRES, VICTORY, OBST, TEXT, COMMS, LOGI, CARGO, AI)  CLICK A ROW OR + NEXT, - PREVIOUS",
                "         PGUP / PGDN FOCUS A ROW, - / = STEP IT",
                "UNITS    P PLACE AT CURSOR  LMB SELECT / DRAG  R ROTATE 45°  DEL REMOVE",
                "         TAB SIDE  V VEHICLE (IN SERVICE AT THE DATE)  N NEW PLATOON",
                "OBJ      O OBJECTIVE AT CURSOR  [ ] RADIUS OF THE SELECTED OBJECTIVE",
                "SUPPLY   S SUPPLY POINT AT CURSOR (SIDE'S STOCK FOR ONE PLATOON)  [ ] HALVE / DOUBLE  R UNLIMITED",
                "FIRES    B BATTERY OF THE SIDE AT CURSOR (DRAG MOVES, DEL REMOVES); TYPE AND STOCKS ON PAGE 3",
                "VICTORY  PAGE 4: ON / OFF, TIME LIMIT, OBJECTIVE TO SEIZE, ATTACKER, LOSS LIMIT",
                "OBSTACLE X AT ONE END, X AT THE OTHER: AN OBSTACLE OF THE SIDE; KIND, MINES, DENSITY, WIDTH ON PAGE 5",
                "         KIT (UNITS PAGE): MINE PLOUGH OR ROLLER OF THE SELECTED TANK   D BRIDGE DEMOLITION (OBST PAGE)",
                "TEXT     PAGE 6: CLICK A ROW AND TYPE (ENTER KEEPS, ESC DROPS, CTRL+V PASTES): SCENARIO, SIDE AND OBJECTIVE NAMES, BRIEFING",
                "COMMS    PAGE 7: J JAMMER AT CURSOR; FRATRICIDE AND POSITION LAG OF THIS SCENARIO.  LOGI 8: RE-ARM EVENTS.  CARGO 9: TRUCK CARGO",
                "AI       PAGE 0: TASKS OF A SIDE'S COMMANDER AI; A AXIS POINT, B BATTLE POSITION, N ALTERNATE AT THE CURSOR",
                "DATE     Y / U YEAR -/+   T START TIME +30 MIN",
                "FILE     CTRL+S SAVE (AS <ID>-CUSTOM)   F9 PLAY TEST",
            ],
        }
    }

    /// Run one screen action (top bar, end panel or the screen menu).
    pub fn act(&mut self, a: ScreenAction, ctx: &Ctx) -> Option<Request> {
        match a {
            ScreenAction::Layer(b) => self.view.base = b,
            ScreenAction::Contours => self.view.contours = !self.view.contours,
            ScreenAction::Grid => self.view.grid = !self.view.grid,
            ScreenAction::Wrecks => {
                if let Mode::Game { game, .. } = &mut self.mode {
                    game.show_wrecks = !game.show_wrecks;
                }
            }
            ScreenAction::Help => return Some(Request::Help),
            ScreenAction::Menu => return Some(Request::Menu),
            ScreenAction::MainMenu => return Some(Request::MainMenu),
            ScreenAction::PlayTest => return Some(Request::PlayTest),
            ScreenAction::BackToEditor => return Some(Request::BackToEditor),
            ScreenAction::Bake => {
                if let Mode::Terrain { bake, .. } = &mut self.mode {
                    bake.request();
                }
            }
            ScreenAction::Save => self.save(ctx),
            ScreenAction::Briefing => {}
            ScreenAction::Restart => self.restart(ctx),
            ScreenAction::Aar => {
                if let Mode::Game { game, .. } = &mut self.mode {
                    if game.aar.is_some() {
                        game.aar = None;
                    } else {
                        game.open_aar();
                    }
                }
            }
            ScreenAction::CloseEnd => {
                if let Mode::Game { end_closed, .. } = &mut self.mode {
                    *end_closed = true;
                }
            }
            ScreenAction::Operation => {
                if let Mode::Game { game, .. } = &self.mode {
                    let w = game.sim.truth();
                    let side = game.side;
                    let conditions: Vec<sim::view::Condition> = (0..w.len())
                        .filter(|&k| w.side[k] == side && w.vehicle[k].is_some() && !w.aircraft(k))
                        .map(|k| w.condition[k])
                        .collect();
                    let enemy: Vec<sim::view::Condition> = (0..w.len())
                        .filter(|&k| w.side[k] != side && w.vehicle[k].is_some() && !w.aircraft(k))
                        .map(|k| w.condition[k])
                        .collect();
                    use sim::view::Condition as C;
                    let count = |f: fn(&C) -> bool| enemy.iter().filter(|c| f(c)).count() as u32;
                    let out = crate::operation::Outcome {
                        conditions,
                        won: game.won.unwrap_or(false),
                        enemy: (
                            enemy.len() as u32,
                            count(|c| *c == C::Destroyed),
                            count(|c| matches!(c, C::MobilityKill | C::FirepowerKill)),
                        ),
                    };
                    return Some(Request::OperationResult(Box::new(out)));
                }
            }
            ScreenAction::NewSeed | ScreenAction::Setup => {
                if let Mode::Game { game, .. } = &self.mode
                    && let Some(p) = &game.scenario.generated
                {
                    let mut p = p.clone();
                    if a == ScreenAction::Setup {
                        return Some(Request::QuickSetup(Box::new(p)));
                    }
                    p.seed += 1;
                    return Some(Request::Quick(Box::new(p), self.map.clone()));
                }
            }
        }
        None
    }

    fn restart(&mut self, ctx: &Ctx) {
        if let Mode::Game { game, end_closed, .. } = &mut self.mode {
            match Game::new(game.scenario.clone(), ctx.ds.clone(), self.map.clone()) {
                Ok(mut g) => {
                    g.log.push_front((String::new(), "SCENARIO RESTARTED.".into()));
                    **game = g;
                    *end_closed = false;
                    self.view.overlay = None;
                }
                Err(e) => game.radio(format!("RESTART FAILED: {e}")),
            }
        }
    }

    fn save(&mut self, ctx: &Ctx) {
        match &mut self.mode {
            Mode::Terrain { editor: ed, bake } => {
                // Saving bakes the current package itself; a background bake would be older.
                bake.cancel();
                let dir = workflow::map_dir(ctx.data_dir, &self.map_id);
                let r = ed.pkg.save(&dir).and_then(|_| {
                    let baked = editor::rebake(&ed.pkg, &ctx.ds.terrain, &workflow::mobility_classes(ctx.ds));
                    baked.save(&dir.join("baked"))?;
                    Ok(baked)
                });
                match r {
                    Ok(b) => {
                        self.previewed.clear();
                        self.map = Arc::new(b);
                        self.view.invalidate(&self.map);
                        ed.unsaved = false;
                        ed.status = format!("SAVED {}", dir.display());
                    }
                    Err(e) => ed.status = format!("SAVE FAILED: {e}"),
                }
            }
            Mode::Scenario { editor: ed } => {
                ed.prepare_save();
                match DataSet::save_scenario(ctx.data_dir, &ed.def) {
                    Ok(p) => {
                        ed.unsaved = false;
                        ed.status = format!("SAVED {}", p.display());
                    }
                    Err(e) => ed.status = format!("SAVE FAILED: {e}"),
                }
            }
            Mode::Game { .. } => {}
        }
    }

    /// Start a background bake if one is wanted, and install a finished one.
    fn poll_bake(&mut self, gfx: &mut Gfx, ds: &Arc<DataSet>) {
        let Mode::Terrain { editor: ed, bake } = &mut self.mode else { return };
        let (base, class) = (self.view.base, &self.view.traffic_class);
        let (shown, previewed) = (&self.map, &self.previewed);
        let ev = bake.poll(|| {
            let (pkg, ds, class) = (ed.pkg.clone(), ds.clone(), class.clone());
            let (shown, previewed) = (shown.clone(), previewed.clone());
            move || {
                let classes = workflow::mobility_classes(&ds);
                let map = editor::rebake_from(&shown, &previewed, &pkg, &ds.terrain, &classes);
                let img = build_layer(base, &class, &map, &ds.terrain);
                Baked { map, base, img }
            }
        });
        match ev {
            BakeEvent::Idle => {}
            BakeEvent::Started => ed.status = "BAKING...".into(),
            BakeEvent::Failed => ed.status = "BAKE FAILED".into(),
            BakeEvent::Done(b) => {
                ed.status = "BAKED".into();
                self.previewed.clear();
                self.map = Arc::new(b.map);
                self.view.replace_map(gfx, &self.map, b.base, &b.img);
            }
        }
    }

    /// One frame of input. Returns what the app should do (menu, help, screen change).
    pub fn update(&mut self, inp: &Input, gfx: &mut Gfx, ctx: &Ctx) -> Option<Request> {
        // A text field of the scenario editor owns the keyboard: everything else sees an input
        // without keys (F-keys excepted) until the field closes.
        let quiet;
        let inp = match &mut self.mode {
            Mode::Scenario { editor } if editor.editing() => {
                editor.edit_text(inp, ctx.ds);
                let mut q = inp.clone();
                q.pressed.retain(|k| matches!(k, Key::F(_)));
                q.held.clear();
                q.typed.clear();
                q.paste = None;
                q.ctrl = false;
                quiet = q;
                &quiet
            }
            Mode::Scenario { editor } => {
                editor.edit_text(inp, ctx.ds);
                inp
            }
            _ => inp,
        };
        self.cam.screen = inp.screen;
        if std::mem::take(&mut self.fit_pending) {
            self.cam.fit_free(self.map.manifest.width_m(), self.map.manifest.height_m());
        }
        if inp.hit(Key::F(10)) || (inp.hit(Key::Escape) && !self.esc_in_use()) {
            return Some(Request::Menu);
        }
        let Buttons { screen: mut screen_buttons, game: mut game_buttons, scenario: scen_buttons } =
            self.buttons(inp.screen, ctx.ds);
        // Buttons under an open context menu are not reachable.
        if let Mode::Game { game, .. } = &mut self.mode {
            game.pause_on_menu = ctx.settings.pause_on_menu;
            game.pause_on_ready = ctx.settings.pause_on_ready;
            game.auto_pause = ctx.settings.auto_pause;
            if game.menu_frames(inp.screen).iter().any(|r| r.contains(inp.mouse)) {
                screen_buttons.clear();
                game_buttons.clear();
            }
        }
        let clicked = hud::clicked(&screen_buttons, inp.mouse, inp.left_pressed)
            .map(Clicked::Screen)
            .or_else(|| hud::clicked(&game_buttons, inp.mouse, inp.left_pressed).map(Clicked::Game))
            .or_else(|| hud::clicked(&scen_buttons, inp.mouse, inp.left_pressed).map(Clicked::Scenario));
        if let Some(Clicked::Screen(a)) = clicked
            && let Some(r) = self.act(a, ctx)
        {
            return Some(r);
        }
        let minimap = self.minimap(inp.screen);
        let in_minimap = minimap.is_some_and(|m| m.r.contains(inp.mouse));
        let over_ui = inp.mouse[1] < hud::TOP_H
            || inp.mouse[1] > inp.screen[1] - hud::STATUS_H
            || hud::hovered(&game_buttons, inp.mouse).is_some()
            || hud::hovered(&screen_buttons, inp.mouse).is_some()
            || hud::hovered(&scen_buttons, inp.mouse).is_some()
            || self.end_panel(inp.screen).is_some_and(|r| r.contains(inp.mouse))
            || match &self.mode {
                Mode::Game { game, .. } => game.panels(inp.screen).iter().any(|r| r.contains(inp.mouse)),
                Mode::Terrain { editor, .. } => editor.over_ui(inp.mouse),
                Mode::Scenario { editor } => editor.over_ui(inp.mouse, ctx.ds),
            };
        // Minimap: click or drag to move the view.
        if let Some(m) = minimap
            && in_minimap
            && (inp.left_pressed || inp.left_down)
        {
            self.cam.centre = m.to_world(inp.mouse);
        }
        // The wheel zooms only over open map; arrow keys belong to an open list or the AAR timeline.
        let (over_menu, arrows_taken) = match &self.mode {
            Mode::Game { game, .. } => {
                (game.menu_frames(inp.screen).iter().any(|r| r.contains(inp.mouse)), game.arrows_in_use())
            }
            _ => (false, false),
        };
        self.camera(inp, ctx.settings, !(over_ui || over_menu), !arrows_taken);

        // Layers (F1–F4 base, F5 contours, F6 grid), help (F7).
        for (n, b) in
            [(1, BaseLayer::Tactical), (2, BaseLayer::Slope), (3, BaseLayer::Trafficability), (4, BaseLayer::LandCover)]
        {
            if inp.hit(Key::F(n)) {
                self.view.base = b;
            }
        }
        if inp.hit(Key::F(5)) {
            self.view.contours = !self.view.contours;
        }
        if inp.hit(Key::F(6)) {
            self.view.grid = !self.view.grid;
        }
        if inp.hit(Key::F(7)) {
            return Some(Request::Help);
        }

        let game_click = match clicked {
            Some(Clicked::Game(a)) => Some(a),
            _ => None,
        };
        let scen_click = match clicked {
            Some(Clicked::Scenario(a)) => Some(a),
            _ => None,
        };
        let mut req = None;
        match &mut self.mode {
            Mode::Game { game, from_editor, end_closed } => {
                if inp.hit(Key::F(9)) && from_editor.is_some() {
                    return Some(Request::BackToEditor);
                }
                game.end_panel_open = game.ended.is_some() && !*end_closed && game.aar.is_none();
                let fx = game.update(inp, &self.cam, over_ui || in_minimap, game_click);
                if let Some(c) = fx.center_on {
                    self.cam.centre = c;
                }
                if let Some(id) = fx.vehicle_data {
                    req = Some(Request::VehicleData(id));
                }
                if fx.clear_overlay {
                    self.view.overlay = None;
                }
                if let Some((rgba, w, h, ox, oy, step)) = fx.viewshed {
                    let tex = gfx.texture(w, h, &rgba);
                    self.view.overlay = Some((tex, [ox, oy, ox + w as f64 * step, oy + h as f64 * step]));
                }
            }
            Mode::Terrain { editor, bake } => {
                let mut fx = editor.update(inp, &self.cam, Arc::make_mut(&mut self.map), over_ui);
                if editor.wants_settle() {
                    fx.rebake |= editor.settle(&ctx.ds.terrain);
                }
                if let Some(r) = fx.preview {
                    self.previewed.push(r);
                    self.view.refresh_rect(gfx, &self.map, &ctx.ds.terrain, r);
                    bake.touch();
                }
                if fx.rebake {
                    bake.request();
                }
                self.poll_bake(gfx, ctx.ds);
                if fx.save {
                    self.save(ctx);
                }
            }
            Mode::Scenario { editor } => {
                let fx = editor.update(inp, &self.cam, ctx.ds, over_ui, scen_click);
                if fx.save {
                    self.save(ctx);
                }
                if fx.play {
                    req = Some(Request::PlayTest);
                }
            }
        }
        // Sounds of this frame (J4), heard from where the map is centred; a few at most per frame.
        if let Mode::Game { game, .. } = &mut self.mode {
            let master = ctx.settings.volume;
            let mut played = [0u8; crate::sfx::Sfx::ALL.len()];
            for (s, at) in std::mem::take(&mut game.sfx) {
                let i = s.index();
                if played[i] >= 2 || master <= 0.0 {
                    continue;
                }
                let reach = match s {
                    crate::sfx::Sfx::Gun => 7000.0,
                    crate::sfx::Sfx::Burst => 9000.0,
                    crate::sfx::Sfx::SmallArms => 2500.0,
                    _ => 1.0,
                };
                let v = at.map_or(1.0, |p| {
                    crate::sfx::at_distance(
                        ((p[0] - self.cam.centre[0]).powi(2) + (p[1] - self.cam.centre[1]).powi(2)).sqrt(),
                        reach,
                    )
                });
                if v > 0.02 {
                    played[i] += 1;
                    gfx.play(i, v * master);
                }
            }
        }
        req
    }

    /// Build missing map textures (every frame, also while a menu covers the screen).
    pub fn ensure_view(&mut self, gfx: &mut Gfx, ds: &DataSet) {
        self.view.ensure(gfx, &self.map, &ds.terrain);
    }

    /// Wheel zooms about the cursor; middle-drag, arrow keys or the screen edge pan.
    fn camera(&mut self, inp: &Input, settings: &Settings, wheel: bool, arrows: bool) {
        if wheel && inp.wheel != 0.0 {
            // 1.5x a notch: from the whole map to a platoon in about five (playtest 2026-12-09:
            // 1.25x was too small a step).
            self.cam.zoom_at(inp.mouse, if inp.wheel > 0.0 { 1.0 / 1.5 } else { 1.5 });
        }
        if inp.middle_down {
            self.cam.pan_px(inp.mouse_delta);
        }
        let pan = settings.pan_speed * inp.frame_time;
        for (k, d) in
            [(Key::Left, [pan, 0.0]), (Key::Right, [-pan, 0.0]), (Key::Up, [0.0, pan]), (Key::Down, [0.0, -pan])]
        {
            if arrows && inp.down(k) && !inp.ctrl {
                self.cam.pan_px(d);
            }
        }
        if settings.edge_pan {
            // A 3 px band: free of the top bar's buttons, which start 4 px down.
            let (m, s) = (inp.mouse, inp.screen);
            let e = 3.0;
            let dx = if m[0] < e {
                pan
            } else if m[0] > s[0] - e {
                -pan
            } else {
                0.0
            };
            let dy = if m[1] < e {
                pan
            } else if m[1] > s[1] - e {
                -pan
            } else {
                0.0
            };
            if dx != 0.0 || dy != 0.0 {
                self.cam.pan_px([dx, dy]);
            }
        }
    }

    pub fn draw(&self, f: &mut Frame, inp: &Input, ds: &DataSet) {
        let Buttons { screen: screen_buttons, game: game_buttons, scenario: scen_buttons } =
            self.buttons(inp.screen, ds);
        let minimap = self.minimap(inp.screen);
        let (cam, view, map) = (&self.cam, &self.view, &self.map);
        f.clear(style::map().void);
        view.draw(f, cam, map);
        // Markings on the map in the map theme's ink (paper: dark on cream).
        f.set_ink(style::world_ink());
        match &self.mode {
            Mode::Game { game, .. } => game.draw_world(f, cam, inp.mouse),
            Mode::Terrain { editor, .. } => editor.draw_world(f, cam, inp.mouse),
            Mode::Scenario { editor } => editor.draw_world(f, cam, ds),
        }
        f.set_ink(None);
        // Top bar (game state text is drawn by the game's own UI on top of it).
        f.rect(0.0, 0.0, inp.screen[0], hud::TOP_H, style::PANEL);
        f.line([0.0, hud::TOP_H], [inp.screen[0], hud::TOP_H], 1.0, style::PANEL_EDGE);
        match &self.mode {
            Mode::Game { game, .. } => {
                game.draw_ui(f, inp.screen);
                if let Some(m) = &minimap {
                    f.rect(m.r.x - 2.0, m.r.y - 2.0, m.r.w + 4.0, m.r.h + 4.0, style::PANEL);
                    view.draw_minimap(f, m, cam);
                    game.draw_minimap(f, m);
                }
                if let (Some(p), Some(end)) = (self.end_panel(inp.screen), &game.ended) {
                    f.rect(p.x, p.y, p.w, p.h, style::PANEL);
                    f.rect_lines(p.x, p.y, p.w, p.h, style::AMBER);
                    f.text("MISSION END", p.x + 20.0, p.y + 12.0, style::FONT_S, style::TEXT_DIM);
                    let tw = f.text_width(end, style::FONT_L);
                    let size = if tw > p.w - 40.0 { style::FONT_S } else { style::FONT_L };
                    f.text(end, p.x + 20.0, p.y + 34.0, size, style::AMBER);
                    for (k, l) in game.score_lines().iter().enumerate() {
                        f.text(l, p.x + 20.0, p.y + 70.0 + k as f32 * 20.0, style::FONT_S, style::TEXT);
                    }
                }
            }
            Mode::Terrain { editor, .. } => {
                f.text(&self.title(), 10.0, 9.0, style::FONT_S, style::AMBER);
                editor.draw_ui(f, inp.screen);
            }
            Mode::Scenario { editor } => {
                f.text(&self.title(), 10.0, 9.0, style::FONT_S, style::AMBER);
                editor.draw_ui(f, inp.screen, ds);
            }
        }
        hud::draw(f, &game_buttons, inp.mouse);
        hud::draw(f, &scen_buttons, inp.mouse);
        hud::draw(f, &screen_buttons, inp.mouse);
        if let Mode::Scenario { editor } = &self.mode {
            editor.draw_overlay(f, ds);
        }
        if view.base == BaseLayer::Trafficability {
            traffic_legend(f, inp.screen);
        }
        status_line(f, inp, cam, map, ds, view.base);
        let menu = match &self.mode {
            Mode::Game { game, .. } => game.menu(),
            _ => None,
        };
        if let Some(m) = menu {
            m.draw(f, inp.screen, inp.mouse);
        } else {
            hud::tooltip(f, &screen_buttons, inp.mouse, inp.screen);
            hud::tooltip(f, &game_buttons, inp.mouse, inp.screen);
            hud::tooltip(f, &scen_buttons, inp.mouse, inp.screen);
        }
    }
}

/// What the GO/NO-GO layer's fills mean (`terrain::shade::trafficability_view`): hatching as
/// well as colour, so colour is never the only cue.
fn traffic_legend(f: &mut render::Frame, screen: P2) {
    let rows = [
        (Rgba(38, 60, 44, 255), None, "GO: 60 % OF CROSS-COUNTRY SPEED OR MORE"),
        (Rgba(96, 84, 40, 255), Some(Rgba(70, 64, 36, 255)), "SLOW-GO: 25-60 %"),
        (Rgba(118, 40, 38, 255), Some(Rgba(60, 24, 24, 255)), "NO-GO: UNDER 25 %"),
    ];
    let (w, h) = (300.0, 12.0 + rows.len() as f32 * 18.0);
    // Bottom right: clear of the selection panel, above the draft strip.
    let (x, y) = (screen[0] - w - 8.0, hud::band_y(screen) - h - 34.0);
    hud::panel(f, hud::Rect::new(x, y, w, h));
    for (k, (fill, hatch, text)) in rows.iter().enumerate() {
        let ry = y + 7.0 + k as f32 * 18.0;
        f.rect(x + 8.0, ry, 22.0, 13.0, *fill);
        if let Some(c) = hatch {
            for d in [4.0, 10.0, 16.0] {
                f.line([x + 8.0 + d, ry + 13.0], [x + 8.0 + d + 5.0, ry], 1.0, *c);
            }
        }
        f.rect_lines(x + 8.0, ry, 22.0, 13.0, style::PANEL_EDGE);
        f.text(text, x + 38.0, ry + 1.0, style::FONT, style::TEXT);
    }
}

fn status_line(f: &mut render::Frame, inp: &Input, cam: &Camera, map: &BakedMap, ds: &DataSet, base: BaseLayer) {
    let p = cam.to_world(inp.mouse);
    let (w, h) = (map.manifest.width_m(), map.manifest.height_m());
    let y = inp.screen[1] - 20.0;
    f.rect(0.0, y - 4.0, inp.screen[0], 24.0, style::PANEL);
    let mut s = String::new();
    if p[0] >= 0.0 && p[1] >= 0.0 && p[0] < w && p[1] < h {
        let hf = &map.elevation;
        let (i, j) = hf.cell_of(p[0], p[1]);
        let lc = ds.terrain.landcover(map.landcover.get(i, j));
        s = format!(
            "GRID {}   ELEV {:.1} M   SLOPE {:.0} %   {}",
            format::grid8(p),
            hf.height(p[0], p[1]),
            hf.node_slope(i, j) * 100.0,
            lc.name.to_uppercase().replace('_', " ")
        );
        let wd = map.water_depth.get(i, j);
        if wd > 0.05 {
            s.push_str(&format!("   WATER {wd:.1} M"));
        }
    }
    f.text(&s, 10.0, y, style::FONT_L - 8, style::TEXT);
    let right = format!("{}   {:.1} M/PX   F7 HELP   ESC MENU", base.label(), cam.mpp);
    let tw = f.text_width(&right, style::FONT_L - 8);
    f.text(&right, inp.screen[0] - tw - 10.0, y, style::FONT_L - 8, style::TEXT_DIM);
}

/// Keyboard / mouse reference over any screen.
pub fn help_overlay(f: &mut Frame, screen: P2, lines: &[&str]) {
    let w = lines.iter().map(|l| f.text_width(l, style::FONT_L - 8)).fold(600.0, f32::max) + 24.0;
    let h = lines.len() as f32 * 20.0 + 48.0;
    let (x, y) = ((screen[0] - w) / 2.0, (screen[1] - h) / 2.0);
    f.rect(x, y, w, h, style::PANEL);
    f.rect_lines(x, y, w, h, style::PANEL_EDGE);
    for (k, l) in lines.iter().enumerate() {
        f.text(l, x + 12.0, y + 12.0 + k as f32 * 20.0, style::FONT_L - 8, style::TEXT);
    }
    f.text("F7 OR ESC CLOSES", x + 12.0, y + h - 26.0, style::FONT_L - 8, style::TEXT_DIM);
}
