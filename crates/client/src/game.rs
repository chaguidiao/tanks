//! Game mode: runs the simulation, shows the side's perceived picture, issues orders.
//!
//! Only `PerceivedWorld` is read for display, selection and orders (CLAUDE.md rule 3).
//! Ground truth is drawn only with the `debug-truth` feature.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use sim::view::{
    Condition, ContactLevel, Graphic, GraphicKind as SimGraphic, GunActivity, OwnUnit, PerceivedWorld, PlatoonId,
    ServiceStage, StepAction, Task, TriggerCondition, WeaponsStatus,
};
use sim::{
    Addressee, Command, DenyReason, EndReason, EntityId, Event, FireKind, FireReport, KillKind, PlatoonReport,
    PositionKind, SideId, Sim, SmokeMode,
};
use sim_data::{AmmoKind, DataSet, Formation, ScenarioDef, Technique};
use terrain::BakedMap;
use terrain::ground::Ground;

use crate::aar::{AarView, Recorder};
use crate::format;
use crate::hud::{self, Button, Look, Rect, TOP_H};
use crate::render::{Frame, Input, Key, P2, Rgba};
use crate::style;
use crate::symbols;
use crate::view::{Camera, Minimap};

mod air;
mod codewords;
mod ctx;
mod engineer;
mod feedback;
mod gfxedit;
mod matrix;
mod planedit;
mod playbook;
mod posture;
mod refs;
mod typed;
use ctx::{MenuTarget, Rmb};
use planedit::{EtaCache, Pick, PlanDraft};
use posture::{Posture, Scope};

/// Time compression steps (DESIGN.md §2.1).
pub const SPEEDS: [u32; 4] = [1, 2, 4, 8];
const MAX_TICKS_PER_FRAME: u32 = 40;
/// Zoomed out beyond this (m/px), platoons are drawn as one symbol (DESIGN.md §10.1).
const AGGREGATE_MPP: f64 = 7.0;

/// A drag shorter than this (px) is a click, not a selection box.
const BOX_MIN_PX: f32 = 8.0;
/// Position error ring of a direction-finding fix on the map (m; the sim gives a few hundred).
const DF_FIX_ERROR_M: f64 = 300.0;
/// Typical error of a radar location (m): `RadarDef.error_m_per_km` at 10 km.
const LOCATION_ERROR_M: f64 = 50.0;
/// A radar location older than this is drawn faint (s): the battery will have displaced.
const LOCATION_STALE_S: f64 = 300.0;
/// Radar locations closer than this (m) are drawn as one marker (the newest).
const LOCATION_MERGE_M: f64 = 250.0;
/// Distance of the REVERSE order (m).
const REVERSE_M: f64 = 100.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    None,
    /// Move: the next left click is the destination.
    Move,
    /// Engage: the next left click picks a contact.
    Engage,
    /// Smoke round: the next left click is the aim point.
    SmokeRound,
    /// Call for fire: the next left click is the target point.
    CallFire,
    /// Adjust fire: the next left click is where the last rounds should have landed.
    AdjustFire,
    /// Battle position: centre chosen, waiting for the threat direction click.
    BattlePosition {
        centre: Option<[f64; 2]>,
    },
    /// Squads: the next left click picks the building to occupy.
    OccupyBuilding,
    Viewshed,
    Los {
        a: Option<[f64; 2]>,
        b: Option<[f64; 2]>,
        result: Option<(bool, f64)>,
    },
    /// Draw a control measure.
    Graphic {
        kind: DrawKind,
        points: Vec<[f64; 2]>,
    },
    /// Plan draft: left clicks add checkpoints at the end of the plan.
    PlanCp,
    /// Plan draft: the next left click gives a point for checkpoint `id` (a bearing, a target or
    /// its new position); `release` = the action goes to the on-release list.
    PlanPick {
        id: u16,
        release: bool,
        pick: Pick,
    },
    /// A drawn graphic picked up from its menu: the next left click puts it down there.
    MoveGraphic {
        id: u32,
    },
    /// Request air support from `asset` (plan AIR-SUPPORT §9): the next click is the CAS target,
    /// or the engagement area (`ea`) and then the helicopters' battle position.
    RequestAir {
        asset: u32,
        mark: sim::view::AirMark,
        danger: bool,
        ea: Option<[f64; 2]>,
    },
    /// Engineers build an obstacle of `kind` (TODO D12): a click at each end of the line.
    BuildObstacle {
        kind: String,
        a: Option<[f64; 2]>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawKind {
    PhaseLine,
    Objective,
    Trp,
}

/// How the next order is issued (DESIGN.md §8.2 contingency orders). One-shot: resets to `Now` after that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderMode {
    Now,
    /// Execute when an enemy is reported across the most recent phase line.
    OnEnemyCrossing,
    /// Execute five minutes from now.
    InFiveMinutes,
}

/// Commands on the command card; each also has a hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    Move,
    Halt,
    BattlePosition,
    Engage,
    Formation,
    Technique,
    Speed,
    Weapons,
    Smoke,
    EngineSmoke,
    SmokeRound,
    CallFire,
    AdjustFire,
    /// Back up 100 m, hull and gun still facing the same way.
    Reverse,
    Ammo,
    BreakContact,
    /// Service-station resupply at the supply point nearest the platoon.
    Resupply,
    /// DISMOUNT the selected carrier platoon's squads, or MOUNT a dismount platoon.
    Dismount,
    /// Recover the selected platoon's immobilised vehicles with a recovery platoon (M8c).
    Recover,
    /// Engineers build an obstacle (TODO D12).
    BuildObstacle,
    /// A bridge layer takes its laid bridge back up (TODO D13).
    RetrieveBridge,
    Contingency,
    NextPlatoon,
    PhaseLine,
    Objective,
    Trp,
    /// GRAPHICS list: phase line, objective, TRP.
    Graphics,
    OnContact,
    Viewshed,
    Los,
    /// Finish the route or phase line being drawn.
    Send,
    UndoPoint,
    Cancel,
    RadiusDown,
    RadiusUp,
    /// Start or continue a plan draft for the selected platoon (adds checkpoints).
    Plan,
    PlanPrev,
    PlanNext,
    PlanDelete,
    PlanRevert,
    /// Remove every checkpoint from the draft, to plan from scratch (undoable).
    PlanClear,
    /// Ctrl+Z / Ctrl+Y: draft edit history.
    Undo,
    Redo,
    /// SHIFT+Y: request air support (the request tool, or its next asset).
    Air,
    /// SHIFT+X: abort the air mission in progress.
    AirAbort,
    /// SHIFT+R: send the air asset home.
    AirReturn,
}

/// What a HUD click or hotkey asks the game to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameAction {
    Pause,
    /// Show or hide the execution matrix (TODO G5).
    Matrix,
    AutoCommander,
    Speed(usize),
    Execute,
    Aar,
    SelectPlatoon(PlatoonId),
    SelectUnit(EntityId),
    /// DATABASE on the selected vehicle's type.
    VehicleData,
    /// Fold the selection panel to its first line, to reach the map under it.
    ToggleInfo,
    Cmd(Cmd),
    /// Plan step list: select checkpoint `id`.
    PlanSelect(u16),
    /// Plan step list: open the selected checkpoint's menu at setting row `k`.
    PlanRow(u8),
    /// Send code word `word` (the doctrine pack's list index).
    CodeWord(u8),
    /// Selection panel: open the menu of contingency order `id`.
    Contingency(u32),
    /// AIR SUPPORT panel: request, abort or return an asset.
    Air(air::AirAct),
}

const PL_NAMES: [&str; 8] = ["RED", "BLUE", "GREEN", "AMBER", "BLACK", "WHITE", "GOLD", "SILVER"];

/// A graphic the player drew with an order (dashed until acknowledged).
#[derive(Debug, Clone)]
pub struct OrderGraphic {
    pub platoon: Option<PlatoonId>,
    pub unit: Option<EntityId>,
    pub kind: GraphicKind,
    pub acknowledged: bool,
}

#[derive(Debug, Clone)]
pub enum GraphicKind {
    Bp {
        centre: [f64; 2],
        radius: f64,
        facing: f64,
        label: String,
    },
    /// Route sent but not yet received: start, checkpoints, destination.
    Route {
        points: Vec<[f64; 2]>,
    },
    /// Plan sent but not yet received.
    Plan {
        plan: sim::view::Plan,
    },
}

/// Side effects for the app (textures, camera etc.).
#[derive(Default)]
pub struct GameFx {
    /// Viewshed overlay: (rgba, w, h, origin x, origin y, step m).
    pub viewshed: Option<(Vec<u8>, usize, usize, f64, f64, f64)>,
    pub clear_overlay: bool,
    /// Centre the camera here.
    pub center_on: Option<[f64; 2]>,
    /// Open the DATABASE on this vehicle type.
    pub vehicle_data: Option<String>,
}

/// Where a platoon resupplies (M8c).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResupplySource {
    /// A supply point, by id (service station).
    Point(u32),
    /// A supply-truck platoon (tailgate).
    Trucks(PlatoonId),
}

pub struct Game {
    pub sim: Sim,
    pub scenario: ScenarioDef,
    pub side: SideId,
    pub sel_platoon: Option<PlatoonId>,
    /// Platoons added with Shift+click; they follow the orders given to `sel_platoon`, and count
    /// only while `also_of` is still the selected platoon.
    also: Vec<PlatoonId>,
    pub also_of: Option<PlatoonId>,
    /// Screen position where a left-button drag started (box selection).
    drag: Option<P2>,
    /// Keyboard cursor for placing points without the mouse (CTRL+ARROWS move, CTRL+SPACE places).
    reticle: Option<[f64; 2]>,
    /// Control groups 1..9 (Ctrl+Shift+N sets, Shift+N recalls): platoons, primary first.
    groups: Vec<Vec<PlatoonId>>,
    pub sel_unit: Option<EntityId>,
    pub info_hidden: bool,
    pub paused: bool,
    pub speed: usize,
    pub tool: Tool,
    pub bp_radius: f64,
    /// Ammunition for the next call for fire.
    pub fire_kind: FireKind,
    pub graphics: Vec<OrderGraphic>,
    /// A single vehicle's queued route, built with Shift+right click and sent when Shift is
    /// released. A platoon's added checkpoints go to its plan draft instead.
    pub draft: Vec<[f64; 2]>,
    /// Platoon whose draft was started by Shift+right click or Shift + an order button: it is
    /// sent when Shift is released.
    quasi: Option<PlatoonId>,
    /// Shift was held at the start of this frame.
    shift_held: bool,
    /// AI CMD was pressed once: the next press hands the side over (playtest 2026-12-09 H2).
    ai_armed: bool,
    /// The commander AI had the player's side at some point: shown with the assists.
    ai_used: bool,
    /// Each platoon's task and destination when the side was handed to the AI, to say what it
    /// changed when command comes back (TODO PT2 H2 follow-ups).
    ai_handover: Vec<PlatoonTask>,
    /// The mission-end panel is up (set by the map screen): the clock stays stopped behind it
    /// (playtest 2026-12-09 M9).
    pub end_panel_open: bool,
    /// Ground point under the cursor when a right click would give an order (ghost order).
    ghost: Option<[f64; 2]>,
    /// The tool just started with Shift held: its result is appended to the platoon's orders.
    append_tool: bool,
    /// A plain right press on the map: moves on release, opens the menu when held.
    rmb: Option<Rmb>,
    /// The open context menu, the map point it was opened at and what was under it.
    menu: Option<hud::PopupMenu<ctx::MenuAct>>,
    menu_world: [f64; 2],
    menu_target_id: MenuTarget,
    /// Option: the clock stops while a context menu is open or a plan is edited.
    pub pause_on_menu: bool,
    /// Option: the clock stops when every platoon waiting on a code word reports set.
    pub pause_on_ready: bool,
    /// Option: events that stop the clock.
    pub auto_pause: crate::settings::AutoPause,
    /// Code words whose platoons were all set at the last check.
    ready_words: Vec<u8>,
    acc: f64,
    prev: Vec<(EntityId, [f64; 2], f64)>,
    pub log: VecDeque<(String, String)>,
    /// Radio messages scrolled back from the newest (0 = following the net).
    radio_back: usize,
    /// Character advance of the radio's font (px), measured while drawing.
    radio_char_w: Cell<f32>,
    /// Contacts the side has seen destroyed, kept after they drop out of the picture.
    kills_seen: BTreeSet<sim::view::ContactId>,
    /// Every contact the side has had, as last reported: after ENDEX the map keeps wrecks and
    /// last-seen positions that the picture has aged out (playtest 2026-12-09 M10).
    contacts_kept: BTreeMap<sim::view::ContactId, sim::view::Contact>,
    /// WRECKS layer (after ENDEX): show the kept contacts. On by default.
    pub show_wrecks: bool,
    /// Per aircraft (callsign): the contacts already reported destroyed when its pass began, so
    /// it can say what the pass did (playtest 2026-12-09 M15).
    pass_seen: BTreeMap<String, BTreeSet<sim::view::ContactId>>,
    /// Air requests made during planning, queued for H-hour (M15).
    air_planned: BTreeMap<u32, sim::view::AirRequest>,
    /// Platoons whose route is held (reported once on the radio; playtest 2026-12-09 M3).
    held_seen: BTreeSet<PlatoonId>,
    /// Sounds of this frame for the map screen to play (J4): what, and where on the map (None =
    /// on the radio, heard at full volume).
    pub sfx: Vec<(crate::sfx::Sfx, Option<[f64; 2]>)>,
    /// Bursts already sounded (their time), so each picture burst sounds once.
    burst_heard: f64,
    /// Sim time of the last event of each AUTO-PAUSE kind: contact, indirect fire.
    pause_last: [Option<f64>; 2],
    /// Why the clock last stopped by itself, until it is restarted.
    pause_reason: Option<&'static str>,
    /// Observer point of the VIEWSHED shown.
    viewshed_at: Option<[f64; 2]>,
    bp_count: u32,
    pub ended: Option<String>,
    /// The side won the battle (set at its end).
    pub won: Option<bool>,
    /// Planning phase: the clock is stopped and orders take effect at H-hour without delay.
    pub planning: bool,
    pub order_mode: OrderMode,
    pub recorder: Recorder,
    pub aar: Option<AarView>,
    /// The typed order line (TODO G7), while open (`/`).
    typed: Option<crate::hud::TextField>,
    /// Opened from a replay file (TODO J6): whether the re-simulation reproduced its end state.
    pub replayed: Option<bool>,
    counts: [u32; 3],
    /// Formation / weapons changes sent but not yet in the picture (orders wait for the next
    /// step, or for the radio): the card shows and cycles from these. (target, value, sent at)
    pending_formation: Vec<(PlatoonId, Formation, f64)>,
    pending_weapons: Vec<(Addressee, WeaponsStatus, f64)>,
    pending_technique: Vec<(PlatoonId, Technique, f64)>,
    pending_speed: Vec<(Addressee, Option<f64>, f64)>,
    /// A posture list asked for by a card button or hotkey; opened once the screen is known.
    posture_request: Option<Posture>,
    graphics_request: bool,
    /// The RESUPPLY source list, asked for while several sources exist.
    resupply_request: bool,
    /// The RECOVER list of recovery platoons, asked for while several exist.
    recover_request: bool,
    /// BUILD OBST pressed with several kinds to choose from: open the list.
    build_request: bool,
    /// HALT (true) / RESUME (false) sent but not yet received.
    pending_held: Vec<(Addressee, bool, f64)>,
    /// Plan being edited (sent with SEND; drawn dashed until then).
    pub plan: Option<PlanDraft>,
    /// While a plan goes out to a multi-selection: its checkpoints that sit on a phase line
    /// (step id, line id); each follower's copy is put back onto the line (TODO G1).
    plan_on_lines: Vec<(u16, u32)>,
    /// The execution matrix panel is shown (TODO G5).
    matrix_shown: bool,
    /// Drafts of the other platoons (they survive selection changes).
    parked: BTreeMap<PlatoonId, PlanDraft>,
    /// What the last replace order overwrote, per platoon: Ctrl+Z brings it back as a draft.
    replaced: BTreeMap<PlatoonId, PlanDraft>,
    /// Checkpoint selected without a draft (selecting never starts one).
    sel_cp: Option<(PlatoonId, u16)>,
    /// Mouse hint line (what the next click does), refreshed every frame.
    hint: String,
    /// REVERT was pressed once and waits for a second press.
    revert_armed: bool,
    /// Left press on a checkpoint: (id, press position, dragging).
    plan_drag: Option<(u16, P2, bool)>,
    /// A menu to open once the camera is known: target, submenu path to open, screen position.
    menu_request: Option<(MenuTarget, Vec<usize>, Option<P2>)>,
    eta: std::cell::RefCell<EtaCache>,
}

impl Game {
    pub fn new(scenario: ScenarioDef, ds: Arc<DataSet>, map: Arc<BakedMap>) -> Result<Self, String> {
        let mut sim = Sim::new(&scenario, ds, map)?;
        // The player commands side 0; its commander AI (if the scenario has one) stays off.
        sim.set_ai_enabled(SideId(0), false);
        let mut g = Self {
            sim,
            scenario,
            side: SideId(0),
            sel_platoon: None,
            also: Vec::new(),
            also_of: None,
            drag: None,
            reticle: None,
            groups: vec![Vec::new(); 9],
            sel_unit: None,
            info_hidden: false,
            paused: true,
            speed: 0,
            tool: Tool::None,
            bp_radius: 250.0,
            fire_kind: FireKind::He,
            graphics: Vec::new(),
            draft: Vec::new(),
            quasi: None,
            shift_held: false,
            ai_armed: false,
            ai_used: false,
            ai_handover: Vec::new(),
            end_panel_open: false,
            ghost: None,
            append_tool: false,
            rmb: None,
            menu: None,
            menu_world: [0.0, 0.0],
            menu_target_id: MenuTarget::Ground,
            pause_on_menu: true,
            pause_on_ready: false,
            auto_pause: crate::settings::AutoPause::Off,
            ready_words: Vec::new(),
            acc: 0.0,
            prev: Vec::new(),
            log: VecDeque::new(),
            radio_back: 0,
            radio_char_w: Cell::new(style::FONT_S as f32 * 0.5),
            kills_seen: BTreeSet::new(),
            contacts_kept: BTreeMap::new(),
            show_wrecks: true,
            pass_seen: BTreeMap::new(),
            air_planned: BTreeMap::new(),
            held_seen: BTreeSet::new(),
            sfx: Vec::new(),
            burst_heard: f64::NEG_INFINITY,
            pause_last: [None; 2],
            pause_reason: None,
            viewshed_at: None,
            bp_count: 0,
            ended: None,
            won: None,
            planning: true,
            order_mode: OrderMode::Now,
            recorder: Recorder::default(),
            aar: None,
            typed: None,
            replayed: None,
            counts: [0; 3],
            pending_formation: Vec::new(),
            pending_weapons: Vec::new(),
            pending_technique: Vec::new(),
            pending_speed: Vec::new(),
            posture_request: None,
            graphics_request: false,
            resupply_request: false,
            recover_request: false,
            build_request: false,
            pending_held: Vec::new(),
            plan: None,
            plan_on_lines: Vec::new(),
            matrix_shown: false,
            parked: BTreeMap::new(),
            replaced: BTreeMap::new(),
            revert_armed: false,
            hint: String::new(),
            sel_cp: None,
            plan_drag: None,
            menu_request: None,
            eta: Default::default(),
        };
        g.capture_prev();
        let name = g.scenario.name.clone();
        g.radio(format!(
            "{name}. PLANNING: ISSUE ORDERS, DRAW GRAPHICS, THEN EXECUTE (ENTER). HOVER A BUTTON FOR HELP, F7 KEYS."
        ));
        Ok(g)
    }

    /// Esc would step back through a pending click, tool, drafted route, timing or selection
    /// (`Cmd::Cancel`); otherwise the app opens its menu. The AAR takes no game hotkeys.
    pub fn esc_in_use(&self) -> bool {
        self.aar.is_none()
            && (self.typed.is_some()
                || self.tool != Tool::None
                || !self.draft.is_empty()
                || self.menu.is_some()
                || self.plan.is_some()
                || self.order_mode != OrderMode::Now
                || self.sel_platoon.is_some()
                || self.sel_unit.is_some())
    }

    /// An open list or the AAR timeline uses the arrow keys, so they do not pan the map.
    pub fn arrows_in_use(&self) -> bool {
        self.menu.is_some() || self.aar.is_some() || self.typed.is_some()
    }

    /// A typed order (TODO G7): parsed against the side's picture into the same commands the
    /// buttons send, or refused on the radio with the reason.
    fn typed_order(&mut self, text: &str) {
        let dir = typed::Directory::of(self.picture());
        let words: Vec<String> = self.sim.doctrine(self.side).map(|d| d.code_words.clone()).unwrap_or_default();
        match typed::parse(text, &dir, &words) {
            Ok(p) => {
                self.radio(p.echo);
                for c in p.cmds {
                    self.sim.submit(self.side, c);
                }
                if let Some(w) = p.code_word {
                    self.send_code_word(w);
                }
            }
            Err(e) => self.radio(format!("ORDER NOT UNDERSTOOD: {e}")),
        }
    }

    pub fn picture(&self) -> &PerceivedWorld {
        self.sim.perceived(self.side)
    }

    pub fn radio(&mut self, text: String) {
        self.log.push_back((format::clock(self.sim.clock_s()), text));
        if self.radio_back > 0 {
            self.radio_back += 1; // keep the same messages in view
        }
        while self.log.len() > 300 {
            self.log.pop_front();
        }
    }

    /// The radio rows in view, top to bottom: (text, message wrapped into it). Newest at the
    /// bottom; `radio_back` scrolls by whole messages. Drawing and clicks share this layout.
    fn radio_rows(&self, screen: P2) -> Vec<(String, String)> {
        let lr = hud::log_frame(screen);
        let n = ((lr.h - 24.0) / RADIO_ROW_H) as usize;
        let max_chars = ((lr.w - 16.0) / self.radio_char_w.get()) as usize;
        let mut rows: Vec<(String, String)> = Vec::new();
        for (t, msg) in self.log.iter().rev().skip(self.radio_back) {
            let chunk = wrap_radio(&format!("{t}  {msg}"), max_chars);
            rows.extend(chunk.into_iter().rev().map(|c| (c, msg.clone())));
            if rows.len() >= n {
                break;
            }
        }
        rows.truncate(n);
        rows.reverse();
        rows
    }

    /// Over the radio panel: the wheel scrolls back through the net, a click on a transmission
    /// with a grid centres the map on it.
    fn radio_input(&mut self, inp: &Input, over_ui: bool, fx: &mut GameFx) {
        let lr = hud::log_frame(inp.screen);
        if !over_ui || self.menu.is_some() || !lr.contains(inp.mouse) {
            return;
        }
        if inp.wheel > 0.0 {
            self.radio_back = (self.radio_back + 1).min(self.log.len().saturating_sub(1));
        } else if inp.wheel < 0.0 {
            self.radio_back = self.radio_back.saturating_sub(1);
        }
        if inp.left_pressed {
            let row = ((inp.mouse[1] - lr.y - 20.0) / RADIO_ROW_H).floor();
            let rows = self.radio_rows(inp.screen);
            if row >= 0.0
                && let Some((_, msg)) = rows.get(row as usize)
                && let Some(at) = format::parse_grid(msg)
            {
                fx.center_on = Some(at);
            }
        }
    }

    fn capture_prev(&mut self) {
        self.prev = self.picture().own.iter().map(|u| (u.id, u.pos, u.heading)).collect();
    }

    fn addressee(&self) -> Option<Addressee> {
        match (self.sel_platoon, self.sel_unit) {
            (Some(p), _) => Some(Addressee::Platoon(p)),
            (None, Some(u)) => Some(Addressee::Unit(u)),
            _ => None,
        }
    }

    /// Callsign used in radio text for a platoon.
    fn platoon_cs(&self, p: PlatoonId) -> String {
        self.picture().platoon(p).map_or("?".into(), |v| v.callsign.clone())
    }

    pub fn order_move(&mut self, unit: EntityId, dest: [f64; 2]) {
        self.order(Command::Move { unit, destination: dest, via: Vec::new(), speed_limit_mps: None });
    }

    /// Centre of the selection's operational vehicles (platoon or single unit).
    fn selection_centre(&self) -> Option<[f64; 2]> {
        let pic = self.picture();
        let ids: Vec<EntityId> = match (self.sel_platoon, self.sel_unit) {
            (Some(p), _) => pic.platoon(p)?.members.clone(),
            (None, Some(u)) => vec![u],
            _ => return None,
        };
        let ps: Vec<[f64; 2]> = ids
            .iter()
            .filter_map(|m| pic.unit(*m))
            .filter(|u| u.condition != Condition::Destroyed)
            .map(|u| u.pos)
            .collect();
        if ps.is_empty() {
            return None;
        }
        let n = ps.len() as f64;
        Some([ps.iter().map(|p| p[0]).sum::<f64>() / n, ps.iter().map(|p| p[1]).sum::<f64>() / n])
    }

    /// Every member of the selection is a squad (infantry orders on the card, TODO G8).
    pub(crate) fn squads_selected(&self) -> bool {
        let Some(to) = self.addressee() else { return false };
        let units: Vec<&OwnUnit> = self.members_of(to).iter().filter_map(|m| self.picture().unit(*m)).collect();
        !units.is_empty() && units.iter().all(|u| u.squad.is_some())
    }

    /// Order the selected squads into the building at `at` (or the nearest one a few metres
    /// off). False if there is none they can enter.
    fn occupy_building_at(&mut self, at: [f64; 2]) -> bool {
        let Some(to) = self.addressee() else { return false };
        let Some(b) = self.sim.map().enterable_building_near(at, 15.0) else { return false };
        let (id, c) = (b.id, [b.centroid[0] as f64, b.centroid[1] as f64]);
        let cs = self.addressee_cs(to);
        self.radio(format!("TO {cs}: OCCUPY BUILDING AT GRID {}.", format::grid(c)));
        self.order(Command::OccupyBuilding { to, building: id });
        true
    }

    /// Move the selection to `dest` through checkpoints `via` (route with checkpoints).
    pub fn issue_move(&mut self, via: Vec<[f64; 2]>, dest: [f64; 2]) {
        self.issue_move_at(via, dest, self.current_speed());
    }

    /// As `issue_move`, with this order's own speed limit (the platoon's own speed setting is what `issue_move` passes).
    pub fn issue_move_at(&mut self, via: Vec<[f64; 2]>, dest: [f64; 2], speed_limit_mps: Option<f64>) {
        if !via.iter().chain([&dest]).all(|p| self.on_map(*p)) {
            self.radio(OFF_MAP.into());
            return;
        }
        // Squads sent onto a building occupy it (TODO B7).
        if via.is_empty()
            && self.squads_selected()
            && self.sim.map().building_at(dest[0], dest[1]).is_some_and(|b| !b.entrances.is_empty())
            && self.occupy_building_at(dest)
        {
            return;
        }
        let start = self.selection_centre();
        let cps: Vec<String> =
            via.iter().enumerate().map(|(i, p)| format!("CP {} GRID {}", i + 1, format::grid(*p))).collect();
        let route_txt = if cps.is_empty() { String::new() } else { format!(" VIA {},", cps.join(", ")) };
        let mut points: Vec<[f64; 2]> = start.into_iter().collect();
        points.extend(via.iter().copied());
        points.push(dest);
        match (self.sel_platoon, self.sel_unit) {
            (Some(p), _) => {
                let technique = self.shown_technique(p).unwrap_or(Technique::Traveling);
                self.remember_replaced(p);
                self.graphics.retain(|g| g.platoon != Some(p));
                self.graphics.push(OrderGraphic {
                    platoon: Some(p),
                    unit: None,
                    kind: GraphicKind::Route { points },
                    acknowledged: false,
                });
                let cs = self.platoon_cs(p);
                self.radio(format!(
                    "TO {cs}: MOVE{route_txt} TO GRID {}, {}{}.",
                    format::grid(dest),
                    format_technique(technique),
                    speed_radio(speed_limit_mps)
                ));
                self.order(Command::PlatoonMove {
                    platoon: p,
                    destination: dest,
                    via,
                    formation: None,
                    technique,
                    speed_limit_mps,
                });
            }
            (None, Some(u)) => {
                self.graphics.retain(|g| g.unit != Some(u));
                self.graphics.push(OrderGraphic {
                    platoon: None,
                    unit: Some(u),
                    kind: GraphicKind::Route { points },
                    acknowledged: false,
                });
                if !cps.is_empty() || speed_limit_mps.is_some() {
                    let cs = self.picture().unit(u).map_or("?".into(), |x| x.callsign.clone());
                    let sp = speed_radio(speed_limit_mps);
                    self.radio(format!("TO {cs}: MOVE{route_txt} TO GRID {}{sp}.", format::grid(dest)));
                }
                self.order(Command::Move { unit: u, destination: dest, via, speed_limit_mps });
            }
            _ => {}
        }
    }

    /// Is this point on the map? Orders to the void are refused.
    pub(super) fn on_map(&self, p: [f64; 2]) -> bool {
        let m = &self.sim.map().manifest;
        (0.0..=m.width_m()).contains(&p[0]) && (0.0..=m.height_m()).contains(&p[1])
    }

    /// Send the drafted route: the last point is the destination.
    fn send_route(&mut self) {
        let mut pts = std::mem::take(&mut self.draft);
        if let Some(dest) = pts.pop() {
            self.issue_move(pts, dest);
        }
    }

    /// Scenario objectives; the one victory depends on has a second ring (DESIGN.md §2.1).
    fn draw_objectives(&self, f: &mut Frame, cam: &Camera) {
        self.draw_objectives_labelled(f, cam, &mut Vec::new());
    }

    /// Objectives, their labels taking places in `labels` so later labels step out of the way.
    fn draw_objectives_labelled(&self, f: &mut Frame, cam: &Camera, labels: &mut Vec<P2>) {
        let decisive = self.scenario.victory.as_ref().and_then(|v| v.objective.as_deref());
        for o in &self.scenario.objectives {
            let p = cam.to_screen(o.centre);
            let r = (o.radius_m / cam.mpp) as f32;
            f.circle_lines(p, r, style::AMBER);
            if decisive == Some(o.name.as_str()) {
                f.circle_lines(p, r + 3.0, style::AMBER);
            }
            let (lx, ly) = (p[0] - r * 0.7, p[1] - r - 16.0);
            // The label is wider than the usual clash width: reserve both halves.
            labels.push([lx, ly]);
            labels.push([lx + 50.0, ly]);
            f.text(&format!("OBJ {}", o.name.to_uppercase()), lx, ly, style::FONT, style::AMBER);
        }
    }

    /// Most recently drawn phase line (trigger reference).
    fn last_phase_line(&self) -> Option<&Graphic> {
        self.picture().graphics.iter().rev().find(|g| matches!(g.kind, SimGraphic::PhaseLine { .. }))
    }

    /// Issue an order according to the planning phase and the current order mode.
    pub fn add_follower(&mut self, p: PlatoonId) {
        self.also.push(p);
    }

    /// Platoons that follow the primary selection's orders.
    fn followers(&self) -> Vec<PlatoonId> {
        if self.also_of.is_some() && self.also_of == self.sel_platoon {
            self.also.iter().copied().filter(|p| self.picture().platoon(*p).is_some()).collect()
        } else {
            Vec::new()
        }
    }

    /// Put each checkpoint that was placed on a phase line back onto it (nearest point), for a
    /// follower's shifted copy of a phase-line plan (TODO G1).
    fn onto_lines(&self, plan: &mut sim::view::Plan) {
        for &(id, line) in &self.plan_on_lines {
            let Some(SimGraphic::PhaseLine { points }) = self.picture().graphic(line).map(|g| g.kind.clone()) else {
                continue;
            };
            if let Some(st) = plan.steps.iter_mut().find(|s| s.id == id) {
                st.at = planedit::nearest_on_line(&points, st.at);
            }
        }
    }

    /// The same order for another platoon of a multi-selection. Destinations keep the platoons'
    /// current offset from the primary, so they move as a group instead of piling onto one point,
    /// but stay on the map.
    fn for_follower(cmd: &Command, primary: PlatoonId, p: PlatoonId, off: [f64; 2], map: [f64; 2]) -> Option<Command> {
        let shift = |v: [f64; 2]| {
            [
                (v[0] + off[0]).clamp(FOLLOWER_EDGE_M, map[0] - FOLLOWER_EDGE_M),
                (v[1] + off[1]).clamp(FOLLOWER_EDGE_M, map[1] - FOLLOWER_EDGE_M),
            ]
        };
        let mut c = cmd.clone();
        match &mut c {
            Command::PlatoonMove { platoon, destination, via, .. } if *platoon == primary => {
                *platoon = p;
                *destination = shift(*destination);
                via.iter_mut().for_each(|v| *v = shift(*v));
            }
            Command::OccupyPosition { platoon, centre, .. } if *platoon == primary => {
                *platoon = p;
                *centre = shift(*centre);
            }
            Command::SetFormation { platoon, .. }
            | Command::SetTechnique { platoon, .. }
            | Command::BreakContact { platoon }
                if *platoon == primary =>
            {
                *platoon = p;
            }
            Command::SetContactReaction { platoon, .. } | Command::Resupply { platoon, .. } if *platoon == primary => {
                *platoon = p
            }
            Command::SetPlan { platoon, plan, .. } if *platoon == primary => {
                // One plan for the group (TODO G2): every checkpoint keeps the platoon's offset;
                // conditions on the primary become conditions on this platoon and the other way
                // round (a wait for "all on the line" names the others); fire and air requests
                // stay with the primary, so a mission is called once.
                *platoon = p;
                for st in &mut plan.steps {
                    st.at = shift(st.at);
                    st.actions.retain(|a| !matches!(a, StepAction::CallForFire { .. } | StepAction::RequestAir { .. }));
                    st.on_release
                        .retain(|a| !matches!(a, StepAction::CallForFire { .. } | StepAction::RequestAir { .. }));
                    let sets = st.wait.iter_mut().chain(st.branch.iter_mut().map(|b| &mut b.when));
                    for c in sets.flat_map(|w| w.conditions.iter_mut()) {
                        swap_platoon(c, primary, p);
                    }
                }
            }
            Command::Halt { to }
            | Command::Resume { to }
            | Command::SetSpeed { to, .. }
            | Command::WeaponsControl { to, .. }
            | Command::Smoke { to, .. }
            | Command::SelectAmmo { to, .. }
                if *to == Addressee::Platoon(primary) =>
            {
                *to = Addressee::Platoon(p);
            }
            _ => return None,
        }
        Some(c)
    }

    /// Order graphic and radio line for a follower platoon, as the primary gets for its own.
    fn follower_note(&mut self, p: PlatoonId, c: &Command) {
        let cs = self.platoon_cs(p);
        let from = self.platoon_centre(p);
        match c {
            Command::SetPlan { plan, .. } if !plan.steps.is_empty() => {
                let last = format::grid(plan.steps[plan.steps.len() - 1].at);
                self.radio(format!("TO {cs}: PLAN, {} CP, LAST CP GRID {last}.", plan.steps.len()));
                self.remember_replaced(p);
                self.graphics.retain(|g| g.platoon != Some(p));
                self.graphics.push(OrderGraphic {
                    platoon: Some(p),
                    unit: None,
                    kind: GraphicKind::Plan { plan: plan.clone() },
                    acknowledged: false,
                });
            }
            Command::PlatoonMove { destination, via, .. } => {
                let mut points: Vec<[f64; 2]> = from.into_iter().collect();
                points.extend(via.iter().copied());
                points.push(*destination);
                self.graphics.retain(|g| g.platoon != Some(p));
                self.graphics.push(OrderGraphic {
                    platoon: Some(p),
                    unit: None,
                    kind: GraphicKind::Route { points },
                    acknowledged: false,
                });
                self.radio(format!("TO {cs}: MOVE TO GRID {}.", format::grid(*destination)));
            }
            Command::OccupyPosition { centre, radius_m, facing, .. } => {
                let label = format!("BP {cs}");
                self.radio(format!("TO {cs}: OCCUPY {label}, HULL-DOWN, ORIENT {} MILS.", format::mils(*facing)));
                self.graphics.retain(|g| g.platoon != Some(p));
                self.graphics.push(OrderGraphic {
                    platoon: Some(p),
                    unit: None,
                    kind: GraphicKind::Bp { centre: *centre, radius: *radius_m, facing: *facing, label },
                    acknowledged: false,
                });
            }
            _ => {}
        }
    }

    pub fn order(&mut self, cmd: Command) {
        let mode = self.order_mode;
        if let Some(primary) = self.sel_platoon {
            let centre = self.platoon_centre(primary);
            for p in self.followers() {
                let off = match (centre, self.platoon_centre(p)) {
                    (Some(a), Some(b)) => [b[0] - a[0], b[1] - a[1]],
                    _ => [0.0, 0.0],
                };
                let m = &self.sim.map().manifest;
                let (w, h) = (m.width_m(), m.height_m());
                if let Some(mut c) = Self::for_follower(&cmd, primary, p, off, [w, h]) {
                    if let Command::SetPlan { plan, .. } = &mut c {
                        self.onto_lines(plan);
                    }
                    self.order_mode = mode;
                    self.follower_note(p, &c);
                    self.order_one(c);
                }
            }
        }
        self.order_mode = mode;
        self.order_one(cmd);
    }

    fn order_one(&mut self, cmd: Command) {
        if self.planning && self.order_mode == OrderMode::Now {
            self.sim.submit_immediate(self.side, cmd);
            return;
        }
        match self.order_mode {
            OrderMode::Now => self.sim.submit(self.side, cmd),
            OrderMode::OnEnemyCrossing => match self.last_phase_line().map(|g| (g.id, g.label.clone())) {
                Some((line, label)) => {
                    self.sim.submit_immediate(
                        self.side,
                        Command::AddTrigger { condition: TriggerCondition::EnemyCrosses { line }, then: Box::new(cmd) },
                    );
                    self.sim.settle();
                    self.radio(format!("CONTINGENCY SET: ON ENEMY CROSSING {label}."));
                }
                None => {
                    self.radio("NO PHASE LINE DRAWN. ORDER SENT NOW.".into());
                    self.sim.submit(self.side, cmd);
                }
            },
            OrderMode::InFiveMinutes => {
                let t = self.sim.time_s() + 300.0;
                self.sim.submit_immediate(
                    self.side,
                    Command::AddTrigger { condition: TriggerCondition::AtTime { time_s: t }, then: Box::new(cmd) },
                );
                self.sim.settle();
                self.radio(format!("CONTINGENCY SET: AT {}.", format::clock(self.sim.clock_s() + 300.0)));
            }
        }
        self.order_mode = OrderMode::Now;
    }

    pub fn advance_ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.capture_prev();
            let events = self.sim.step();
            self.recorder.observe(&self.sim, &events);
            for e in events {
                self.on_event(&e);
            }
            // Each tick: a long scripted advance would otherwise outlast the picture's expiry.
            for c in &self.sim.perceived(self.side).contacts {
                self.contacts_kept.insert(c.id, c.clone());
            }
        }
        self.prune_pending();
        // Bursts the side has seen or heard (the picture's impacts), once each.
        let new: Vec<([f64; 2], f64)> =
            self.picture().impacts.iter().filter(|i| i.time_s > self.burst_heard).map(|i| (i.pos, i.time_s)).collect();
        for (p, t) in new {
            self.sfx.push((crate::sfx::Sfx::Burst, Some(p)));
            self.burst_heard = self.burst_heard.max(t);
        }
        if n > 0 {
            let seen: Vec<_> = self.picture().contacts.iter().filter(|c| c.destroyed).map(|c| c.id).collect();
            self.kills_seen.extend(seen);
            self.report_held();
            self.check_ready();
        }
    }

    /// A platoon whose move was held without the player's HALT (its contact drill) says so once,
    /// with how to continue (playtest 2026-12-09 M3).
    fn report_held(&mut self) {
        let held: Vec<(PlatoonId, String)> = self
            .picture()
            .platoons
            .iter()
            .filter(|p| p.task == "HALTED, ROUTE HELD")
            .map(|p| (p.id, p.callsign.clone()))
            .collect();
        self.held_seen.retain(|p| held.iter().any(|h| h.0 == *p));
        for (p, cs) in held {
            if self.held_seen.insert(p) {
                self.radio(format!("{cs}: HALTED, ROUTE HELD. RESUME (H) TO CONTINUE."));
            }
        }
    }

    fn on_event(&mut self, e: &Event) {
        match e {
            Event::OrderReceived { side, to: Addressee::Platoon(p) } if *side == self.side => {
                for g in self.graphics.iter_mut().filter(|g| g.platoon == Some(*p)) {
                    g.acknowledged = true;
                }
                // The platoon now shows its own planned route.
                self.graphics.retain(|g| {
                    !(g.platoon == Some(*p) && matches!(g.kind, GraphicKind::Route { .. } | GraphicKind::Plan { .. }))
                });
            }
            Event::RoutePlanned { unit, .. } | Event::NoRoute { unit } => {
                self.graphics.retain(|g| g.unit != Some(*unit));
            }
            _ => {}
        }
        match e {
            Event::Fired { from, .. } => self.sfx.push((crate::sfx::Sfx::Gun, Some(*from))),
            Event::Volley { from, .. } => self.sfx.push((crate::sfx::Sfx::SmallArms, Some(*from))),
            _ => {}
        }
        if let Some(t) = radio_text(e, self.sim.perceived(self.side), self) {
            self.sfx.push((crate::sfx::Sfx::Radio, None));
            if let Event::ScenarioEnd { winner, .. } = e {
                self.won = Some(*winner == Some(self.side));
            }
            if matches!(e, Event::ScenarioEnd { .. }) {
                self.ended = Some(t.clone());
                // The campaign record (J2): authored scenarios only, not quick battles.
                if let Event::ScenarioEnd { winner, .. } = e
                    && self.scenario.generated.is_none()
                    && let Err(err) = crate::userdata::record_result(&self.scenario.id, *winner == Some(self.side))
                {
                    eprintln!("warning: progress not saved: {err}");
                }
                self.paused = true;
            }
            self.radio(t);
            if let Some(line) = self.pass_bda(e) {
                self.radio(line);
            }
            if let Some(why) = self.auto_pause_for(e)
                && !self.planning
            {
                self.paused = true;
                self.pause_reason = Some(why);
            }
        }
    }

    /// Battle damage of an attack pass as the side's own picture shows it (M15): at IN the
    /// contacts already destroyed are noted; at OFF the ones newly destroyed near the target are
    /// reported by type, or NO EFFECT OBSERVED.
    fn pass_bda(&mut self, e: &Event) -> Option<String> {
        let Event::Air { side, asset, report } = e else { return None };
        if *side != self.side {
            return None;
        }
        let pic = self.sim.perceived(self.side);
        let dead = || pic.contacts.iter().filter(|c| c.destroyed).map(|c| c.id).collect::<BTreeSet<_>>();
        match report {
            sim::AirReport::In { callsign, .. } => {
                self.pass_seen.entry(callsign.clone()).or_insert_with(dead);
                None
            }
            sim::AirReport::Off { callsign, .. } => {
                let before = self.pass_seen.remove(callsign)?;
                let (at, r) = match pic.air.iter().find(|a| a.id == *asset)?.task.as_ref()? {
                    sim::view::AirRequest::Cas { target, .. } => (*target, 400.0),
                    sim::view::AirRequest::AttackByFire { centre, radius_m, .. } => (*centre, radius_m + 300.0),
                };
                let mut kinds: BTreeMap<String, u32> = BTreeMap::new();
                let mut claimed = Vec::new();
                for c in pic.contacts.iter().filter(|c| c.destroyed && !before.contains(&c.id)) {
                    if (c.pos[0] - at[0]).hypot(c.pos[1] - at[1]) <= r {
                        claimed.push(c.id);
                        let name = c.type_name.clone().unwrap_or_else(|| match c.kind {
                            Some(sim::view::ContactKind::Infantry) => "SQUAD".into(),
                            Some(sim::view::ContactKind::Supply) => "TRUCK".into(),
                            _ => "VEHICLE".into(),
                        });
                        *kinds.entry(name).or_default() += 1;
                    }
                }
                // A kill is reported once, by the first aircraft off after it.
                for seen in self.pass_seen.values_mut() {
                    seen.extend(claimed.iter().copied());
                }
                Some(if kinds.is_empty() {
                    format!("{callsign}: NO EFFECT OBSERVED.")
                } else {
                    let list: Vec<String> = kinds.iter().map(|(k, n)| format!("{n} {k}")).collect();
                    format!("{callsign}: BDA, {} DESTROYED.", list.join(", "))
                })
            }
            _ => None,
        }
    }

    /// Why this event stops the clock under the AUTO-PAUSE option, if it does. Contact and
    /// indirect fire stop it once per engagement: only after a quiet spell of that kind. Every
    /// loss of the player's own stops it.
    fn auto_pause_for(&mut self, e: &Event) -> Option<&'static str> {
        let ap = self.auto_pause;
        let now = self.sim.time_s();
        let mut first_of = |kind: usize| {
            let quiet = self.pause_last[kind].is_none_or(|t| now - t >= AUTO_PAUSE_QUIET_S);
            self.pause_last[kind] = Some(now);
            quiet
        };
        match e {
            Event::SpotReport { side, new: true, .. } if *side == self.side && ap.on_contact() => {
                first_of(0).then_some("NEW CONTACT")
            }
            Event::PlatoonReport { side, report: PlatoonReport::IndirectFire { .. }, .. }
                if *side == self.side && ap.on_fire() =>
            {
                first_of(1).then_some("INDIRECT FIRE")
            }
            Event::Hit { unit, kill: Some(KillKind::Catastrophic), .. }
                if ap.on_loss() && self.picture().unit(*unit).is_some() =>
            {
                Some("VEHICLE LOST")
            }
            _ => None,
        }
    }

    /// Hotkeys, as the same actions the HUD buttons issue.
    fn hotkeys(&self, inp: &Input) -> Vec<GameAction> {
        use Cmd as C;
        let mut a = Vec::new();
        if inp.hit(Key::F(9)) {
            a.push(GameAction::AutoCommander);
        }
        let drawing_line = matches!(&self.tool, Tool::Graphic { kind: DrawKind::PhaseLine, .. });
        let air_ea = matches!(self.tool, Tool::RequestAir { ea: Some(_), .. });
        if inp.hit(Key::Enter) {
            if drawing_line || air_ea || !self.draft.is_empty() || self.plan.is_some() {
                a.push(GameAction::Cmd(C::Send));
            } else if self.planning {
                a.push(GameAction::Execute);
            }
        }
        if inp.ctrl {
            if inp.hit(Key::Char('m')) {
                a.push(GameAction::Matrix);
            }
            if inp.hit(Key::Char('z')) {
                a.push(GameAction::Cmd(if inp.shift { C::Redo } else { C::Undo }));
            }
            if inp.hit(Key::Char('y')) {
                a.push(GameAction::Cmd(C::Redo));
            }
        }
        for (k, c) in [
            (Key::Char('k'), C::Contingency),
            (Key::Char('v'), C::Viewshed),
            (Key::Char('l'), C::Los),
            (Key::Char('b'), C::BattlePosition),
            (Key::LeftBracket, C::RadiusDown),
            (Key::RightBracket, C::RadiusUp),
            (Key::Char('t'), C::Technique),
            (Key::Char('s'), C::Speed),
            (Key::Char('f'), C::Formation),
            (Key::Char('w'), C::Weapons),
            (Key::Char('z'), C::Smoke),
            (
                Key::Char('e'),
                if self.engineer_platoon().is_some() {
                    C::BuildObstacle
                } else if self.bridge_platoon().is_some() {
                    C::RetrieveBridge
                } else {
                    C::EngineSmoke
                },
            ),
            (Key::Char('n'), C::SmokeRound),
            (Key::Char('y'), C::CallFire),
            (Key::Char('j'), C::AdjustFire),
            (Key::Char('d'), C::Reverse),
            (Key::Char('q'), C::Ammo),
            (Key::Char('x'), C::BreakContact),
            (Key::Char('r'), C::Resupply),
            (Key::Char('u'), C::Dismount),
            (Key::Char('o'), C::Recover),
            (Key::Char('h'), C::Halt),
            (Key::Char('m'), C::Move),
            (Key::Char('a'), C::Engage),
            (Key::Tab, C::NextPlatoon),
            (Key::Escape, C::Cancel),
            (Key::Backspace, C::UndoPoint),
            (Key::Char('p'), C::Plan),
            (Key::Char(','), C::PlanPrev),
            (Key::Char('.'), C::PlanNext),
            (Key::Char('c'), C::OnContact),
            (Key::Char('g'), C::Graphics),
            (Key::Delete, C::PlanDelete),
        ] {
            // SHIFT+Y / X / R: air support (request, abort, return).
            let air = match k {
                Key::Char('y') => Some(C::Air),
                Key::Char('x') => Some(C::AirAbort),
                Key::Char('r') => Some(C::AirReturn),
                _ => None,
            };
            if inp.hit(k)
                && inp.shift
                && !inp.ctrl
                && let Some(c) = air
            {
                a.push(GameAction::Cmd(c));
            } else if inp.hit(k) && !(inp.ctrl && matches!(k, Key::Char(_))) {
                a.push(GameAction::Cmd(c));
            }
        }
        if inp.hit(Key::Space) && !inp.ctrl {
            a.push(GameAction::Pause);
        }
        if inp.hit(Key::Char('i')) {
            a.push(GameAction::VehicleData);
        }
        for k in 0..SPEEDS.len() {
            if inp.hit(Key::Num(k as u8 + 1)) && !inp.ctrl && !inp.shift {
                a.push(GameAction::Speed(k));
            }
        }
        // Ctrl+1..9: code words in the doctrine pack's order.
        for k in 1..=9u8 {
            if inp.ctrl && !inp.shift && inp.hit(Key::Num(k)) {
                a.push(GameAction::CodeWord(k - 1));
            }
        }
        a
    }

    /// Keyboard placement: while a tool waits for a map point, CTRL+ARROWS move a cursor (100 m,
    /// SHIFT 500 m) and CTRL+SPACE is a left click on it. The click goes through the same
    /// path as the mouse by handing `update_inner` an input with the mouse on the cursor.
    fn keyboard_click(&mut self, inp: &Input, cam: &Camera) -> Option<(Input, Option<[f64; 2]>)> {
        let waiting = !matches!(self.tool, Tool::None | Tool::Viewshed);
        if !waiting || !inp.ctrl {
            if !waiting {
                self.reticle = None;
            }
            return None;
        }
        let step = if inp.shift { 500.0 } else { 100.0 };
        let d = [
            f64::from(i8::from(inp.hit(Key::Right)) - i8::from(inp.hit(Key::Left))),
            f64::from(i8::from(inp.hit(Key::Up)) - i8::from(inp.hit(Key::Down))),
        ];
        let place = inp.hit(Key::Space);
        if d == [0.0, 0.0] && !place {
            return None;
        }
        let at = self.reticle.or_else(|| self.selection_centre()).unwrap_or(cam.centre);
        let (w, h) = (self.sim.map().manifest.width_m(), self.sim.map().manifest.height_m());
        let at = [(at[0] + d[0] * step).clamp(0.0, w), (at[1] + d[1] * step).clamp(0.0, h)];
        self.reticle = Some(at);
        let mut quiet = inp.clone();
        quiet.pressed.retain(|k| !matches!(k, Key::Left | Key::Right | Key::Up | Key::Down | Key::Space));
        if !place {
            let s = cam.to_screen(at);
            let off = s[0] < 60.0 || s[1] < 60.0 || s[0] > inp.screen[0] - 60.0 || s[1] > inp.screen[1] - 60.0;
            return Some((quiet, off.then_some(at)));
        }
        quiet.mouse = cam.to_screen(at);
        quiet.left_pressed = true;
        quiet.left_down = true;
        quiet.ctrl = false;
        Some((quiet, None))
    }

    pub fn update(&mut self, inp: &Input, cam: &Camera, over_ui: bool, clicked: Option<GameAction>) -> GameFx {
        if self.typed.is_some() {
            return self.update_inner(inp, cam, over_ui, None);
        }
        match self.keyboard_click(inp, cam) {
            Some((k, centre)) => {
                let mut fx = self.update_inner(&k, cam, false, clicked);
                fx.center_on = fx.center_on.or(centre);
                fx
            }
            None => self.update_inner(inp, cam, over_ui, clicked),
        }
    }

    fn update_inner(&mut self, inp: &Input, cam: &Camera, over_ui: bool, clicked: Option<GameAction>) -> GameFx {
        let mut fx = GameFx::default();
        self.shift_held = inp.shift;
        if inp.hit(Key::F(8)) || clicked == Some(GameAction::Aar) {
            self.toggle_aar();
        }
        if let Some(a) = &mut self.aar {
            a.update(inp, &self.recorder);
            if inp.ctrl && inp.hit(Key::Char('r')) {
                let rep = sim::Replay::record(&self.sim);
                let dir = crate::settings::Settings::replay_dir();
                let path = dir.join(format!("replay-{}.ron", self.scenario.id));
                let shown = path.display();
                let msg = std::fs::create_dir_all(&dir)
                    .and_then(|_| std::fs::write(&path, rep.to_ron()))
                    .map_or_else(|e| format!("REPLAY SAVE FAILED: {shown}: {e}"), |_| format!("REPLAY SAVED: {shown}"));
                self.radio(msg);
            }
            return fx;
        }
        // The typed order line (TODO G7): while open it takes every key.
        if self.typed.is_none() && inp.hit(Key::Char('/')) {
            self.typed = Some(crate::hud::TextField::new("", 90, false));
            return fx;
        }
        if let Some(tf) = &mut self.typed {
            match tf.edit(inp) {
                crate::hud::TextEvent::Commit => {
                    let text = tf.text.clone();
                    self.typed = None;
                    self.typed_order(&text);
                }
                crate::hud::TextEvent::Cancel => self.typed = None,
                crate::hud::TextEvent::Editing => {}
            }
            return fx;
        }
        self.control_groups(inp);
        self.radio_input(inp, over_ui, &mut fx);
        if inp.left_released {
            if let Some(start) = self.drag.take()
                && self.tool == Tool::None
                && (start[0] - inp.mouse[0]).abs().max((start[1] - inp.mouse[1]).abs()) > BOX_MIN_PX
            {
                self.box_select(cam, start, inp.mouse, inp.shift);
            }
        } else if !inp.left_down {
            self.drag = None;
        }
        let menu_was_open = self.menu.is_some();
        let mut actions = if menu_was_open { Vec::new() } else { self.hotkeys(inp) };
        actions.extend(clicked.filter(|a| *a != GameAction::Aar));
        for a in actions {
            self.act(a, &mut fx);
        }

        self.sync_drafts();
        self.open_requested_menu(cam, inp);
        self.open_posture_menu(inp);
        self.open_graphics_menu(inp);
        self.open_resupply_menu(inp);
        self.open_recover_menu(inp);
        self.open_build_menu(inp);
        let world = cam.to_world(inp.mouse);
        let swallowed = self.rmb_update(inp, cam, over_ui, &mut fx) || menu_was_open;
        let over_ui = over_ui || swallowed;
        if self.plan_mouse(inp, cam, over_ui) {
        } else if !over_ui && inp.left_pressed {
            if self.tool == Tool::None {
                self.drag = Some(inp.mouse);
            }
            match self.tool.clone() {
                Tool::None => self.select(cam, inp.mouse, inp.ctrl, inp.shift),
                Tool::PlanCp => self.plan_add_cp(world),
                Tool::PlanPick { id, release, pick } => {
                    self.plan_pick(id, release, pick, world);
                    self.tool = Tool::None;
                }
                Tool::Move => {
                    if std::mem::take(&mut self.append_tool) {
                        self.shift_append(world);
                    } else {
                        self.issue_move(Vec::new(), world);
                    }
                    self.tool = Tool::None;
                }
                Tool::Engage => {
                    self.engage_at(cam, inp.mouse);
                    self.tool = Tool::None;
                }
                Tool::SmokeRound => {
                    self.fire_smoke_round(world);
                    self.tool = Tool::None;
                }
                Tool::CallFire => {
                    self.call_for_fire(world);
                    self.tool = Tool::None;
                }
                Tool::AdjustFire => {
                    self.adjust_fire(world);
                    self.tool = Tool::None;
                }
                Tool::OccupyBuilding => {
                    if self.occupy_building_at(world) {
                        self.tool = Tool::None;
                    }
                }
                Tool::BattlePosition { centre: None } => self.tool = Tool::BattlePosition { centre: Some(world) },
                Tool::BattlePosition { centre: Some(c) } => {
                    let facing = ai::drive::bearing(c, world);
                    self.issue_bp(c, facing);
                    self.tool = Tool::None;
                }
                Tool::Viewshed => {
                    self.viewshed_at = Some(world);
                    fx.viewshed = Some(self.viewshed(world));
                }
                Tool::Los { a: None, .. } | Tool::Los { b: Some(_), .. } => {
                    self.tool = Tool::Los { a: Some(world), b: None, result: None };
                }
                Tool::Los { a: Some(a), b: None, .. } => {
                    let r = self.los(a, world);
                    self.tool = Tool::Los { a: Some(a), b: Some(world), result: Some(r) };
                }
                Tool::MoveGraphic { id } => {
                    self.place_moved_graphic(id, world);
                    self.tool = Tool::None;
                }
                Tool::RequestAir { .. } => self.air_click(world),
                Tool::BuildObstacle { kind, a } => self.build_obstacle_click(kind, a, world),
                Tool::Graphic { kind, mut points } => match kind {
                    DrawKind::PhaseLine => {
                        points.push(world);
                        self.tool = Tool::Graphic { kind, points };
                    }
                    DrawKind::Objective if points.is_empty() => self.tool = Tool::Graphic { kind, points: vec![world] },
                    DrawKind::Objective => {
                        self.counts[1] += 1;
                        let r =
                            ((world[0] - points[0][0]).powi(2) + (world[1] - points[0][1]).powi(2)).sqrt().max(50.0);
                        let label = format!("OBJ {}", (b'A' + ((self.counts[1] - 1) % 26) as u8) as char);
                        self.add_graphic(label, SimGraphic::Objective { centre: points[0], radius: r });
                        self.tool = Tool::Graphic { kind, points: vec![] };
                    }
                    DrawKind::Trp => {
                        self.counts[2] += 1;
                        let label = format!("TRP {}", self.counts[2]);
                        self.add_graphic(label, SimGraphic::Trp { at: world });
                    }
                },
            }
        }
        if !over_ui && inp.right_pressed {
            match self.tool.clone() {
                // Right click cancels the pending click first and leaves the tool at the second
                // press; points already placed stay (CONTROL-UX.md §5.2).
                Tool::BattlePosition { centre: Some(_) } => self.tool = Tool::BattlePosition { centre: None },
                Tool::Los { a: Some(_), .. } => self.tool = Tool::Los { a: None, b: None, result: None },
                Tool::BuildObstacle { kind, a: Some(_) } => self.tool = Tool::BuildObstacle { kind, a: None },
                Tool::Graphic { kind: DrawKind::PhaseLine, points } if points.len() >= 2 => {
                    self.add_phase_line(points);
                    self.tool = Tool::None;
                }
                Tool::Graphic { kind: DrawKind::Objective, points } if !points.is_empty() => {
                    self.tool = Tool::Graphic { kind: DrawKind::Objective, points: vec![] };
                }
                Tool::Move
                | Tool::Engage
                | Tool::SmokeRound
                | Tool::CallFire
                | Tool::AdjustFire
                | Tool::BattlePosition { .. }
                | Tool::OccupyBuilding
                | Tool::Graphic { .. }
                | Tool::MoveGraphic { .. }
                | Tool::RequestAir { .. }
                | Tool::BuildObstacle { .. }
                | Tool::PlanCp
                | Tool::PlanPick { .. } => {
                    self.tool = Tool::None;
                }
                _ if inp.ctrl => self.engage_at(cam, inp.mouse),
                _ if inp.shift => self.shift_append(world),
                // A plain right click moves on release; held, or on an object, it opens the menu.
                _ => self.arm_rmb(inp),
            }
        }
        // Shift released: the checkpoints added with it go out as one order.
        if !inp.shift {
            self.flush_quasi();
        }
        self.ghost = self.compute_ghost(inp, cam, over_ui);
        let editing = self.menu.is_some() || self.plan.is_some();
        self.hint = self.compute_hint(inp, cam, over_ui);
        if !self.paused && !self.planning && !(editing && self.pause_on_menu) {
            self.acc += inp.frame_time as f64 * SPEEDS[self.speed] as f64;
            let n = ((self.acc / sim::DT) as u32).min(MAX_TICKS_PER_FRAME);
            self.acc -= n as f64 * sim::DT;
            self.acc = self.acc.min(sim::DT * 2.0);
            self.advance_ticks(n);
        }
        fx
    }

    fn toggle_aar(&mut self) {
        if self.aar.is_some() {
            self.aar = None;
        } else {
            self.open_aar();
        }
    }

    fn act(&mut self, a: GameAction, fx: &mut GameFx) {
        if a != GameAction::AutoCommander {
            self.ai_armed = false;
        }
        match a {
            GameAction::Pause => {
                if self.planning {
                    self.radio("PLANNING PHASE: EXECUTE (ENTER) TO START THE CLOCK.".into());
                } else if self.end_panel_open {
                    self.paused = true;
                } else {
                    self.paused = !self.paused;
                    self.pause_reason = None;
                }
            }
            GameAction::Speed(k) => {
                self.speed = k.min(SPEEDS.len() - 1);
                self.pause_reason = None;
                if !self.planning && self.ended.is_none() {
                    self.paused = false;
                }
            }
            GameAction::Execute => self.execute(),
            GameAction::Aar => self.toggle_aar(),
            GameAction::Matrix => self.matrix_shown = !self.matrix_shown,
            GameAction::AutoCommander => {
                if self.sim.has_commander(self.side) {
                    let on = !self.sim.ai_on(self.side);
                    // Handing the side over re-tasks every platoon: the first press only asks.
                    if on && !self.ai_armed {
                        self.ai_armed = true;
                        self.radio(
                            "AI CMD: THE COMMANDER AI WILL TAKE YOUR SIDE AND RE-TASK EVERY PLATOON. PRESS AI CMD AGAIN TO CONFIRM."
                                .into(),
                        );
                        return;
                    }
                    self.ai_armed = false;
                    self.ai_used |= on;
                    if on {
                        self.ai_handover = platoon_tasks(self.sim.perceived(self.side));
                    }
                    self.sim.submit_immediate(self.side, sim::Command::AutoCommander { on });
                    self.sim.settle();
                    self.radio(
                        if on {
                            "AI CMD: THE COMMANDER AI HAS YOUR SIDE."
                        } else {
                            "AI CMD OFF: YOU HAVE COMMAND. THE AI'S LAST ORDERS STAND."
                        }
                        .into(),
                    );
                    if !on {
                        let before = std::mem::take(&mut self.ai_handover);
                        for line in ai_changes(&before, &platoon_tasks(self.sim.perceived(self.side))) {
                            self.radio(line);
                        }
                    }
                }
            }
            // Shift+click adds or removes a platoon (playtest 2026-12-09 H4); a plain click on a
            // grouped selection selects that platoon alone.
            GameAction::SelectPlatoon(p) if self.shift_held && self.sel_platoon.is_some() => {
                let mut ps: Vec<PlatoonId> = self.sel_platoon.into_iter().chain(self.followers()).collect();
                match ps.iter().position(|q| *q == p) {
                    Some(i) if ps.len() > 1 => {
                        ps.remove(i);
                    }
                    Some(_) => {}
                    None => ps.push(p),
                }
                self.select_platoons(&ps);
                self.draft.clear();
            }
            GameAction::SelectPlatoon(p) => {
                if self.sel_platoon == Some(p) && self.followers().is_empty() {
                    fx.center_on = self.selection_centre();
                } else {
                    self.also.clear();
                    self.also_of = None;
                    self.sel_platoon = Some(p);
                    self.sel_unit = self.picture().platoon(p).and_then(|v| v.members.first().copied());
                    self.draft.clear();
                }
            }
            GameAction::SelectUnit(u) => {
                if self.sel_unit == Some(u) && self.sel_platoon.is_none() {
                    fx.center_on = self.selection_centre();
                } else {
                    self.sel_unit = Some(u);
                    self.sel_platoon = None;
                    self.draft.clear();
                }
            }
            GameAction::ToggleInfo => self.info_hidden = !self.info_hidden,
            GameAction::VehicleData => {
                fx.vehicle_data = self.sel_unit.and_then(|u| self.picture().unit(u)).map(|u| u.vehicle_id.clone());
            }
            GameAction::Cmd(c) => self.command(c, fx),
            GameAction::PlanSelect(id) => {
                self.select_cp(id);
            }
            GameAction::PlanRow(k) => {
                if let Some(id) = self.selected_cp() {
                    self.menu_request = Some((MenuTarget::PlanCp(id), planedit::row_path(k), None));
                }
            }
            GameAction::CodeWord(w) => self.send_code_word(w),
            GameAction::Contingency(id) => self.menu_request = Some((MenuTarget::Trigger(id), Vec::new(), None)),
            GameAction::Air(a) => self.air_act(a),
        }
    }

    fn toggle_tool(&mut self, t: Tool) {
        self.tool = if std::mem::discriminant(&self.tool) == std::mem::discriminant(&t) { Tool::None } else { t };
    }

    /// Run a command-card action outside the frame loop (scripted checks: `--press`).
    pub fn press(&mut self, c: Cmd) {
        self.command(c, &mut GameFx::default());
    }

    /// Run a HUD action outside the frame loop (scripted checks).
    pub fn act_now(&mut self, a: GameAction) {
        self.act(a, &mut GameFx::default());
    }

    /// Put `plan` in a draft for platoon `p`, and send it (scripted checks: `--plan`).
    pub fn edit_plan(&mut self, p: PlatoonId, plan: sim::view::Plan, send: bool) {
        let sel = plan.steps.first().map(|s| s.id);
        self.plan = Some(PlanDraft::new(p, plan, sel, None, Vec::new()));
        if send {
            self.send_plan();
        }
    }

    /// Index of a code word of the side's doctrine pack, by name.
    pub fn code_word_index(&self, name: &str) -> Option<u8> {
        let d = self.sim.doctrine(self.side)?;
        d.code_words.iter().position(|w| w.eq_ignore_ascii_case(name)).map(|i| i as u8)
    }

    fn command(&mut self, c: Cmd, fx: &mut GameFx) {
        if c != Cmd::PlanRevert {
            self.revert_armed = false;
        }
        let selected = self.addressee().is_some();
        if matches!(c, Cmd::BattlePosition | Cmd::Engage | Cmd::Weapons | Cmd::Ammo) && self.unarmed_selected() {
            return;
        }
        if self.tool == Tool::Viewshed && !matches!(c, Cmd::Viewshed) {
            fx.clear_overlay = true;
            self.viewshed_at = None;
        }
        match c {
            Cmd::Move if selected => {
                self.toggle_tool(Tool::Move);
                self.append_tool = self.shift_held && self.tool == Tool::Move && self.sel_platoon.is_some();
            }
            Cmd::Engage if self.sel_unit.is_some() => self.toggle_tool(Tool::Engage),
            Cmd::SmokeRound if self.smoke_rounds(self.addressee()) > 0 => self.toggle_tool(Tool::SmokeRound),
            Cmd::CallFire => {
                if self.picture().fire_support.is_empty() {
                    self.radio("NO FIRE SUPPORT AVAILABLE.".into());
                } else if self.tool == Tool::CallFire {
                    self.fire_kind = self.next_fire_kind();
                } else {
                    self.tool = Tool::CallFire;
                }
            }
            Cmd::AdjustFire => {
                // Same order of reasons as the button's tooltip (`feedback::adjust_tip`).
                if self.fire_battery().is_none() {
                    self.radio(feedback::NO_FIRE_SUPPORT.into());
                } else if self.last_burst().is_none() {
                    self.radio(feedback::NO_BURST_OBSERVED.into());
                } else {
                    self.toggle_tool(Tool::AdjustFire);
                }
            }
            Cmd::Ammo => self.request_posture(Posture::Ammo),
            Cmd::OnContact => self.request_posture(Posture::OnContact),
            Cmd::Graphics => self.graphics_request = true,
            Cmd::BattlePosition if self.squads_selected() => self.toggle_tool(Tool::OccupyBuilding),
            Cmd::BattlePosition if self.sel_platoon.is_some() => {
                self.toggle_tool(Tool::BattlePosition { centre: None });
                self.append_tool = self.shift_held && matches!(self.tool, Tool::BattlePosition { .. });
            }
            // One toggle: HALT keeps the route (or BP order); pressed again it is RESUME.
            Cmd::Halt => {
                if let Some(to) = self.addressee() {
                    self.draft.clear();
                    let cs = self.addressee_cs(to);
                    let resume = self.shown_held(to);
                    if resume {
                        self.order(Command::Resume { to });
                        self.radio(format!("TO {cs}: CONTINUE MISSION."));
                    } else {
                        self.order(Command::Halt { to });
                        self.radio(format!("TO {cs}: HALT."));
                        if let Addressee::Platoon(p) = to {
                            self.held_seen.insert(p);
                        }
                    }
                    let busy = self.has_plan(to);
                    if self.order_mode == OrderMode::Now && (resume || busy) {
                        self.pending_held.retain(|x| x.0 != to);
                        self.pending_held.push((to, !resume, self.sim.time_s()));
                    }
                }
            }
            Cmd::Formation => self.request_posture(Posture::Formation),
            Cmd::Technique => self.request_posture(Posture::Technique),
            Cmd::Speed => self.request_posture(Posture::Speed),
            Cmd::Weapons => self.request_posture(Posture::Weapons),
            Cmd::Smoke if self.shift_held && self.append_smoke() => {}
            Cmd::Smoke => {
                if let Some(to) = self.addressee() {
                    let cs = self.addressee_cs(to);
                    self.order(Command::Smoke { to, mode: SmokeMode::Screen });
                    self.radio(format!("TO {cs}: SMOKE."));
                }
            }
            Cmd::BuildObstacle => self.build_obstacle_pressed(),
            Cmd::RetrieveBridge => self.retrieve_bridge_pressed(),
            Cmd::EngineSmoke => {
                if let Some(to) = self.addressee()
                    && let Some(on) = self.engine_smoke(to)
                {
                    let cs = self.addressee_cs(to);
                    let mode = if on { SmokeMode::EngineOff } else { SmokeMode::EngineOn };
                    self.order(Command::Smoke { to, mode });
                    self.radio(format!("TO {cs}: ENGINE SMOKE {}.", if on { "OFF" } else { "ON" }));
                }
            }
            Cmd::BreakContact => {
                if let Some(p) = self.sel_platoon {
                    let cs = self.platoon_cs(p);
                    self.remember_replaced(p);
                    self.order(Command::BreakContact { platoon: p });
                    self.radio(format!("TO {cs}: BREAK CONTACT."));
                }
            }
            Cmd::Dismount => {
                if let Some((p, mount, _)) = self.troops_order() {
                    let cs = self.platoon_cs(p);
                    self.remember_replaced(p);
                    if mount {
                        self.order(Command::Mount { platoon: p });
                        self.radio(format!("TO {cs}: MOUNT UP."));
                    } else {
                        self.order(Command::Dismount { platoon: p });
                        self.radio(format!("TO {cs}: DISMOUNT."));
                    }
                }
            }
            Cmd::Resupply => {
                if let Some(p) = self.sel_platoon {
                    let sources = self.resupply_sources(p);
                    match sources.iter().filter(|s| s.2).count() {
                        0 => {}
                        1 => {
                            let s = sources.into_iter().find(|s| s.2).expect("one");
                            self.send_resupply(p, s.0);
                        }
                        _ => self.resupply_request = true,
                    }
                }
            }
            Cmd::Recover => {
                if let Some(p) = self.sel_platoon {
                    let by = self.recovery_platoons(p);
                    match by.iter().filter(|s| s.2).count() {
                        0 => {}
                        1 => {
                            let s = by.into_iter().find(|s| s.2).expect("one");
                            self.send_recover(p, s.0);
                        }
                        _ => self.recover_request = true,
                    }
                }
            }
            Cmd::Contingency => {
                self.order_mode = match self.order_mode {
                    OrderMode::Now => OrderMode::OnEnemyCrossing,
                    OrderMode::OnEnemyCrossing => OrderMode::InFiveMinutes,
                    OrderMode::InFiveMinutes => OrderMode::Now,
                };
            }
            Cmd::Reverse => {
                if let Some(to) = self.addressee() {
                    let cs = self.addressee_cs(to);
                    self.order(Command::Reverse { to, distance_m: REVERSE_M });
                    self.radio(format!("TO {cs}: REVERSE {} M.", REVERSE_M as u32));
                }
            }
            Cmd::NextPlatoon if matches!(self.tool, Tool::RequestAir { .. }) => self.air_tool(None),
            Cmd::NextPlatoon => {
                let ps: Vec<(PlatoonId, Option<EntityId>)> =
                    self.picture().platoons.iter().map(|p| (p.id, p.members.first().copied())).collect();
                if !ps.is_empty() {
                    let i = self
                        .sel_platoon
                        .and_then(|s| ps.iter().position(|p| p.0 == s))
                        .map_or(0, |i| (i + 1) % ps.len());
                    self.sel_platoon = Some(ps[i].0);
                    self.sel_unit = ps[i].1;
                    self.draft.clear();
                }
            }
            Cmd::PhaseLine => self.toggle_tool_graphic(DrawKind::PhaseLine),
            Cmd::Objective => self.toggle_tool_graphic(DrawKind::Objective),
            Cmd::Trp => self.toggle_tool_graphic(DrawKind::Trp),
            Cmd::Viewshed => {
                self.tool = if self.tool == Tool::Viewshed { Tool::None } else { Tool::Viewshed };
                fx.clear_overlay = true;
                self.viewshed_at = None;
            }
            Cmd::Los => self.toggle_tool(Tool::Los { a: None, b: None, result: None }),
            Cmd::Send if self.air_send_without_bp() => {}
            Cmd::Air => self.air_tool(None),
            Cmd::AirAbort => self.abort_air(None),
            Cmd::AirReturn => self.return_air(None),
            Cmd::RadiusDown if matches!(self.tool, Tool::RequestAir { .. }) => self.air_cycle_mark(),
            Cmd::RadiusUp if matches!(self.tool, Tool::RequestAir { .. }) => self.air_toggle_danger(),
            // Enter finishes the phase line and closes the tool, so the next Enter is EXECUTE as
            // the guide says (playtest 2026-12-09 H5); with fewer than two points it just closes.
            Cmd::Send => match self.tool.clone() {
                Tool::Graphic { kind: DrawKind::PhaseLine, points } => {
                    if points.len() >= 2 {
                        self.add_phase_line(points);
                    }
                    self.tool = Tool::None;
                }
                _ if self.plan.is_some() && self.draft.is_empty() => self.send_plan(),
                _ => self.send_route(),
            },
            Cmd::UndoPoint => {
                if let Tool::Graphic { points, .. } = &mut self.tool {
                    points.pop();
                } else if self.tool == Tool::PlanCp {
                    if let Some(id) = self.plan.as_ref().and_then(|d| d.plan.steps.last()).map(|s| s.id) {
                        self.plan_delete(id);
                    }
                } else {
                    self.draft.pop();
                }
            }
            Cmd::Plan => match self.sel_platoon {
                Some(p) => {
                    if self.plan.is_none() {
                        self.plan_start(p);
                    }
                    self.toggle_tool(Tool::PlanCp);
                }
                None => self.radio("SELECT A PLATOON TO PLAN.".into()),
            },
            Cmd::PlanPrev | Cmd::PlanNext => self.plan_step_sel(c == Cmd::PlanNext),
            Cmd::PlanDelete => {
                if let Some(id) = self.selected_cp()
                    && self.ensure_draft()
                {
                    self.plan_delete(id);
                }
            }
            Cmd::PlanRevert => self.plan_revert_asked(),
            Cmd::PlanClear => self.plan_clear(),
            Cmd::Undo => self.plan_undo(),
            Cmd::Redo => self.plan_redo(),
            // Esc steps back one level and never discards a draft (it waits parked).
            Cmd::Cancel => {
                if let Some(t) = self.tool_one_back() {
                    self.tool = t;
                } else if self.tool != Tool::None || !self.draft.is_empty() {
                    self.tool = Tool::None;
                    self.draft.clear();
                } else if self.order_mode != OrderMode::Now {
                    self.order_mode = OrderMode::Now;
                } else {
                    self.sel_platoon = None;
                    self.sel_unit = None;
                }
            }
            Cmd::RadiusDown => self.bp_radius = (self.bp_radius / 1.25).max(100.0),
            Cmd::RadiusUp => self.bp_radius = (self.bp_radius * 1.25).min(800.0),
            Cmd::Move | Cmd::Engage | Cmd::BattlePosition | Cmd::SmokeRound => {
                self.radio("NO UNIT SELECTED.".into());
            }
        }
    }

    /// The tool with its pending click cancelled, if it has one (Esc and right click first
    /// cancel the click, then leave the tool).
    fn tool_one_back(&self) -> Option<Tool> {
        match &self.tool {
            Tool::BattlePosition { centre: Some(_) } => Some(Tool::BattlePosition { centre: None }),
            Tool::Los { a: Some(_), .. } => Some(Tool::Los { a: None, b: None, result: None }),
            Tool::BuildObstacle { kind, a: Some(_) } => Some(Tool::BuildObstacle { kind: kind.clone(), a: None }),
            Tool::Graphic { kind: DrawKind::Objective, points } if !points.is_empty() => {
                Some(Tool::Graphic { kind: DrawKind::Objective, points: vec![] })
            }
            _ => None,
        }
    }

    /// Selecting the active graphic tool again turns it off.
    fn toggle_tool_graphic(&mut self, kind: DrawKind) {
        match &self.tool {
            Tool::Graphic { kind: k, .. } if *k == kind => self.tool = Tool::None,
            _ => self.tool = Tool::Graphic { kind, points: vec![] },
        }
    }

    /// Halted with an order held for RESUME, or as just ordered if not yet received.
    fn shown_held(&self, to: Addressee) -> bool {
        if let Some(h) = self.pending_held.iter().find(|x| x.0 == to) {
            return h.1;
        }
        self.actual_held(to)
    }

    fn actual_held(&self, to: Addressee) -> bool {
        let pic = self.picture();
        match to {
            Addressee::Unit(u) => pic.unit(u).is_some_and(|u| u.held),
            Addressee::Platoon(p) => pic.platoon(p).is_some_and(|v| v.held),
        }
    }

    /// Moving or occupying: something a HALT would hold.
    fn has_plan(&self, to: Addressee) -> bool {
        let pic = self.picture();
        match to {
            Addressee::Unit(u) => pic.unit(u).is_some_and(|u| u.platoon.is_none() && u.route.len() >= 2),
            Addressee::Platoon(p) => {
                pic.platoon(p).is_some_and(|v| !v.waypoints.is_empty() || v.task.starts_with("OCCUPYING"))
            }
        }
    }

    /// MAX, then the side's doctrine march speeds.
    fn speed_presets(&self) -> Vec<Option<f64>> {
        let mut v = vec![None];
        if let Some(d) = self.sim.doctrine(self.side) {
            v.extend(d.speed_limits_mps.iter().map(|s| Some(s.get())));
        }
        v
    }

    fn addressee_cs(&self, to: Addressee) -> String {
        match to {
            Addressee::Platoon(p) => self.platoon_cs(p),
            Addressee::Unit(u) => self.picture().unit(u).map_or("?".into(), |x| x.callsign.clone()),
        }
    }

    /// Platoon formation, or the one just ordered if not yet acknowledged.
    fn shown_formation(&self, p: PlatoonId) -> Option<Formation> {
        if let Some(f) = self.pending_formation.iter().find(|x| x.0 == p) {
            return Some(f.1);
        }
        self.picture().platoon(p).map(|v| v.formation)
    }

    /// Drop pending changes once the picture shows them (or after a minute, if overtaken).
    fn prune_pending(&mut self) {
        let now = self.sim.time_s();
        let fresh = |t: f64| now - t < 60.0;
        let mut pf = std::mem::take(&mut self.pending_formation);
        pf.retain(|&(p, f, t)| fresh(t) && self.picture().platoon(p).is_some_and(|v| v.formation != f));
        self.pending_formation = pf;
        let mut pw = std::mem::take(&mut self.pending_weapons);
        pw.retain(|&(to, w, t)| fresh(t) && self.actual_weapons(to).is_some_and(|a| a != w));
        self.pending_weapons = pw;
        let mut pt = std::mem::take(&mut self.pending_technique);
        pt.retain(|&(p, t, ts)| fresh(ts) && self.picture().platoon(p).is_some_and(|v| v.technique != t));
        self.pending_technique = pt;
        let mut ps = std::mem::take(&mut self.pending_speed);
        ps.retain(|&(to, s, ts)| fresh(ts) && self.actual_speed(to).is_some_and(|a| a != s));
        self.pending_speed = ps;
        let mut ph = std::mem::take(&mut self.pending_held);
        ph.retain(|&(to, h, t)| fresh(t) && self.actual_held(to) != h);
        self.pending_held = ph;
    }

    fn actual_weapons(&self, to: Addressee) -> Option<WeaponsStatus> {
        let pic = self.picture();
        match to {
            Addressee::Unit(u) => pic.unit(u).map(|u| u.weapons),
            Addressee::Platoon(p) => pic.platoon(p)?.members.first().and_then(|u| pic.unit(*u)).map(|u| u.weapons),
        }
    }

    /// Grenade salvos left across the selection.
    /// Rounds of tank-gun smoke carried by the selection.
    fn smoke_rounds(&self, to: Option<Addressee>) -> u32 {
        let Some(to) = to else { return 0 };
        self.members_of(to)
            .iter()
            .filter_map(|m| self.picture().unit(*m))
            .flat_map(|u| u.rounds.iter())
            .filter(|(l, _)| l == AmmoKind::Smoke.label())
            .map(|(_, n)| *n)
            .sum()
    }

    fn members_of(&self, to: Addressee) -> Vec<EntityId> {
        match to {
            Addressee::Unit(u) => vec![u],
            Addressee::Platoon(p) => self.picture().platoon(p).map_or(Vec::new(), |v| v.members.clone()),
        }
    }

    /// Ammunition selection shown for the selection (its first vehicle): the chosen type or None
    /// for AUTO, plus the selectable types it carries (smoke is fired by mission, never selected).
    fn ammo_choice(&self, to: Addressee) -> Option<(Option<AmmoKind>, Vec<AmmoKind>)> {
        let pic = self.picture();
        let u = self.members_of(to).into_iter().find_map(|m| pic.unit(m))?;
        let by_label = |l: &str| AmmoKind::ALL.into_iter().find(|k| k.label() == l);
        let kinds: Vec<AmmoKind> = u
            .rounds
            .iter()
            .filter(|(_, n)| *n > 0)
            .filter_map(|(l, _)| by_label(l))
            .filter(|k| *k != AmmoKind::Smoke)
            .collect();
        let chosen = u.ammo_selected.as_deref().and_then(by_label);
        Some((chosen, kinds))
    }

    fn fire_smoke_round(&mut self, at: [f64; 2]) {
        if let Some(to) = self.addressee() {
            let cs = self.addressee_cs(to);
            self.order(Command::FireSmoke { to, at, rounds: 1 });
            self.radio(format!("TO {cs}: SMOKE, GRID {}.", format::grid(at)));
        }
    }

    /// The battery a call for fire goes to: the first idle one with rounds of the chosen kind.
    fn fire_battery(&self) -> Option<&sim::view::BatteryView> {
        let b = &self.picture().fire_support;
        let has = |v: &&sim::view::BatteryView| match self.fire_kind {
            FireKind::He => v.he_rounds > 0,
            FireKind::Smoke => v.smoke_rounds > 0,
            FireKind::Mines => v.mine_rounds > 0,
        };
        b.iter().filter(has).find(|v| v.status == sim::view::BatteryStatus::Ready).or_else(|| b.first())
    }

    /// Any of the side's batteries holds scatterable-mine rounds (TODO F15).
    pub(crate) fn mines_available(&self) -> bool {
        self.picture().fire_support.iter().any(|b| b.mine_rounds > 0)
    }

    /// The kind Y selects next while calling for fire: HE, SMOKE, then MINES when a battery has them.
    fn next_fire_kind(&self) -> FireKind {
        match self.fire_kind {
            FireKind::He => FireKind::Smoke,
            FireKind::Smoke if self.mines_available() => FireKind::Mines,
            _ => FireKind::He,
        }
    }

    /// The kinds Y cycles through, for the prompts.
    pub(crate) fn fire_kind_cycle(&self) -> &'static str {
        if self.mines_available() { "HE / SMOKE / MINES" } else { "HE / SMOKE" }
    }

    fn call_for_fire(&mut self, at: [f64; 2]) {
        let Some((id, cs)) = self.fire_battery().map(|b| (b.id, b.callsign.clone())) else { return };
        let kind = self.fire_kind;
        let (volleys, what) = (fire_volleys(kind), fire_kind_name(kind));
        self.order(Command::CallForFire { battery: id, at, kind, volleys });
        self.radio(format!("TO {cs}: FIRE MISSION, GRID {}, {what}, FIRE FOR EFFECT, OVER.", format::grid(at)));
    }

    /// Centre of the most recent group of bursts the side has observed (rounds within 10 s of the
    /// newest one), the base of an adjustment.
    fn last_burst(&self) -> Option<[f64; 2]> {
        let imp = &self.picture().impacts;
        let newest = imp.iter().map(|i| i.time_s).fold(f64::NEG_INFINITY, f64::max);
        let group: Vec<_> = imp.iter().filter(|i| newest - i.time_s <= 10.0).collect();
        if group.is_empty() {
            return None;
        }
        let n = group.len() as f64;
        Some([group.iter().map(|i| i.pos[0]).sum::<f64>() / n, group.iter().map(|i| i.pos[1]).sum::<f64>() / n])
    }

    fn adjust_fire(&mut self, want: [f64; 2]) {
        let Some(seen) = self.last_burst() else { return };
        let Some((id, cs)) = self.fire_battery().map(|b| (b.id, b.callsign.clone())) else { return };
        let shift = [want[0] - seen[0], want[1] - seen[1]];
        let (ns, ew) = (if shift[1] >= 0.0 { "NORTH" } else { "SOUTH" }, if shift[0] >= 0.0 { "EAST" } else { "WEST" });
        self.order(Command::AdjustFire { battery: id, shift, volleys: 2 });
        self.radio(format!(
            "TO {cs}: ADJUST FIRE, {ns} {:.0}, {ew} {:.0}, FIRE FOR EFFECT, OVER.",
            shift[1].abs().round(),
            shift[0].abs().round()
        ));
    }

    /// Platoon `p` as troops: (a dismount platoon: every member a squad, its carriers carry
    /// squads).
    pub(crate) fn troop_roles(&self, p: PlatoonId) -> (bool, bool) {
        let pic = self.picture();
        let Some(pv) = pic.platoon(p) else { return (false, false) };
        let units: Vec<&OwnUnit> = pv.members.iter().filter_map(|m| pic.unit(*m)).collect();
        let squads = !units.is_empty() && units.iter().all(|u| u.squad.is_some());
        let carries =
            pic.own.iter().any(|u| u.squad.as_ref().and_then(|s| s.carrier).is_some_and(|c| pv.members.contains(&c)));
        (squads, carries)
    }

    /// DISMOUNT / MOUNT for the selected platoon (plan M8B-INFANTRY §6, TODO B14): (platoon,
    /// mount?, squads concerned). A carrier platoon with squads aboard dismounts them; a dismount
    /// platoon, or a carrier platoon whose squads are all out, mounts.
    fn troops_order(&self) -> Option<(PlatoonId, bool, usize)> {
        let p = self.sel_platoon?;
        let pic = self.picture();
        let pv = pic.platoon(p)?;
        let squads: Vec<&OwnUnit> =
            pic.own.iter().filter(|u| u.squad.is_some() && u.condition != Condition::Destroyed).collect();
        let mounted = |u: &&OwnUnit| u.squad.as_ref().is_some_and(|s| s.posture == sim::view::SquadPosture::Mounted);
        let carried: Vec<&&OwnUnit> = squads
            .iter()
            .filter(|u| u.squad.as_ref().and_then(|s| s.carrier).is_some_and(|c| pv.members.contains(&c)))
            .collect();
        let own: Vec<&&OwnUnit> = squads.iter().filter(|u| u.platoon == Some(p)).collect();
        if !carried.is_empty() {
            let aboard = carried.iter().filter(|u| mounted(u)).count();
            return Some(if aboard > 0 { (p, false, aboard) } else { (p, true, carried.len()) });
        }
        let aboard = own.iter().filter(|u| mounted(u)).count();
        if aboard > 0 {
            return Some((p, false, aboard));
        }
        let out = own.iter().filter(|u| !mounted(u) && u.squad.as_ref().is_some_and(|s| s.carrier.is_some())).count();
        (out > 0).then_some((p, true, out))
    }

    /// The supply point a RESUPPLY order sends platoon `p` to: the one it is already going to,
    /// else the nearest to the platoon.
    /// Where platoon `p` can resupply (M8c): supply points, nearest first (service station), then
    /// the side's supply-truck platoons (tailgate). (source, label, available).
    pub(crate) fn resupply_sources(&self, p: PlatoonId) -> Vec<(ResupplySource, String, bool)> {
        let pic = self.picture();
        let mut out = Vec::new();
        // Supply trucks reload (and refuel) at a supply point only (TODO C8).
        let trucks = self.is_truck_platoon(p);
        if let Some(at) = self.platoon_centre(p) {
            let d = |q: [f64; 2]| (q[0] - at[0]).powi(2) + (q[1] - at[1]).powi(2);
            let mut points: Vec<&sim::view::SupplyPointView> = pic.supply_points.iter().collect();
            points.sort_by(|a, b| d(a.pos).total_cmp(&d(b.pos)));
            for sp in points {
                let how = if trucks { "RELOAD" } else { "SERVICE STATION" };
                out.push((ResupplySource::Point(sp.id), format!("AT {} ({how})", sp.callsign), true));
            }
        }
        if trucks {
            return out;
        }
        for pv in pic.platoons.iter().filter(|pv| self.is_truck_platoon(pv.id)) {
            let loaded = pv.members.iter().filter_map(|m| pic.unit(*m)).any(|u| {
                u.condition != Condition::Destroyed
                    && u.cargo.as_ref().is_some_and(|c| c.fuel_l > 0.0 || c.smoke_salvos > 0 || !c.rounds.is_empty())
            });
            let idle = pv.task == "HALTED";
            let why = if !loaded {
                " (EMPTY)"
            } else if !idle {
                " (BUSY)"
            } else {
                ""
            };
            out.push((ResupplySource::Trucks(pv.id), format!("BY {} (TAILGATE){why}", pv.callsign), loaded && idle));
        }
        out
    }

    /// A platoon of supply trucks.
    pub(crate) fn is_truck_platoon(&self, p: PlatoonId) -> bool {
        let pic = self.picture();
        pic.platoon(p).is_some_and(|pv| pv.members.iter().filter_map(|m| pic.unit(*m)).any(|u| u.cargo.is_some()))
    }

    /// The selection is supply trucks or recovery vehicles only (M8c): no gun to fight with, so
    /// the card leaves out BATTLE POS, ENGAGE, WEAPONS and AMMO (TODO C5).
    pub(crate) fn unarmed_selected(&self) -> bool {
        let Some(to) = self.addressee() else { return false };
        let units: Vec<&OwnUnit> = self.members_of(to).iter().filter_map(|m| self.picture().unit(*m)).collect();
        !units.is_empty() && units.iter().all(|u| u.cargo.is_some() || u.recovery_vehicle)
    }

    /// A vehicle type with tow gear (M8c recovery).
    pub(crate) fn is_recovery_vehicle(&self, u: &OwnUnit) -> bool {
        u.recovery_vehicle
    }

    /// A platoon of recovery vehicles.
    pub(crate) fn is_recovery_platoon(&self, p: PlatoonId) -> bool {
        let pic = self.picture();
        pic.platoon(p)
            .is_some_and(|pv| pv.members.iter().filter_map(|m| pic.unit(*m)).any(|u| self.is_recovery_vehicle(u)))
    }

    /// Immobilised (mobility-kill) vehicles of platoon `p`, by callsign.
    pub(crate) fn immobilised(&self, p: PlatoonId) -> Vec<String> {
        let pic = self.picture();
        pic.platoon(p).map_or(Vec::new(), |pv| {
            pv.members
                .iter()
                .filter_map(|m| pic.unit(*m))
                .filter(|u| u.condition == Condition::MobilityKill)
                .map(|u| u.callsign.clone())
                .collect()
        })
    }

    /// Recovery platoons that can recover platoon `p`'s immobilised vehicles: (platoon, label,
    /// available). Available = it has a vehicle able to move and `p` has an immobilised vehicle.
    pub(crate) fn recovery_platoons(&self, p: PlatoonId) -> Vec<(PlatoonId, String, bool)> {
        let pic = self.picture();
        if self.is_recovery_platoon(p) || pic.platoon(p).is_none() {
            return Vec::new();
        }
        let waiting = !self.immobilised(p).is_empty();
        pic.platoons
            .iter()
            .filter(|pv| self.is_recovery_platoon(pv.id))
            .map(|pv| {
                let able = pv
                    .members
                    .iter()
                    .filter_map(|m| pic.unit(*m))
                    .any(|u| matches!(u.condition, Condition::Operational | Condition::FirepowerKill));
                let why = if !able {
                    " (OUT OF ACTION)"
                } else if pv.task.starts_with("RECOVERING") {
                    " (BUSY)"
                } else {
                    ""
                };
                (pv.id, format!("BY {}{why}", pv.callsign), able && waiting)
            })
            .collect()
    }

    pub(crate) fn send_recover(&mut self, p: PlatoonId, by: PlatoonId) {
        let (cs, rcs) = (self.platoon_cs(p), self.platoon_cs(by));
        let which = self.immobilised(p).join(", ");
        self.remember_replaced(by);
        self.order(Command::Recover { platoon: p, by });
        self.radio(format!("TO {rcs}: RECOVER {which} OF {cs} TO UMCP."));
    }

    pub(crate) fn send_resupply(&mut self, p: PlatoonId, src: ResupplySource) {
        let cs = self.platoon_cs(p);
        self.remember_replaced(p);
        match src {
            ResupplySource::Point(id) => {
                let sp = self.picture().supply_points.iter().find(|s| s.id == id).map(|s| s.callsign.clone());
                self.order(Command::Resupply { platoon: p, point: id });
                let what = if self.is_truck_platoon(p) { "RELOAD" } else { "RESUPPLY" };
                self.radio(format!("TO {cs}: {what} AT {}.", sp.unwrap_or_default()));
            }
            ResupplySource::Trucks(t) => {
                let tcs = self.platoon_cs(t);
                self.order(Command::Tailgate { platoon: p, trucks: t });
                self.radio(format!("TO {cs}, {tcs}: TAILGATE RESUPPLY, {tcs} TO {cs}."));
            }
        }
    }

    fn resupply_point(&self, p: PlatoonId) -> Option<&sim::view::SupplyPointView> {
        let pic = self.picture();
        if let Some(id) = pic.platoon(p).and_then(|v| v.resupply_at) {
            return pic.supply_points.iter().find(|sp| sp.id == id);
        }
        let at = self.platoon_centre(p)?;
        let d = |q: [f64; 2]| (q[0] - at[0]).powi(2) + (q[1] - at[1]).powi(2);
        pic.supply_points.iter().min_by(|a, b| d(a.pos).total_cmp(&d(b.pos)))
    }

    fn smoke_salvos(&self, to: Addressee) -> u32 {
        let pic = self.picture();
        match to {
            Addressee::Unit(u) => pic.unit(u).map_or(0, |u| u.smoke_salvos),
            Addressee::Platoon(p) => pic
                .platoon(p)
                .map_or(0, |v| v.members.iter().filter_map(|m| pic.unit(*m)).map(|u| u.smoke_salvos).sum()),
        }
    }

    /// Engine smoke state of the selection (its first vehicle that has it): None = no vehicle has it.
    fn engine_smoke(&self, to: Addressee) -> Option<bool> {
        let pic = self.picture();
        match to {
            Addressee::Unit(u) => pic.unit(u)?.engine_smoke,
            Addressee::Platoon(p) => {
                pic.platoon(p)?.members.iter().filter_map(|m| pic.unit(*m)).find_map(|u| u.engine_smoke)
            }
        }
    }

    /// Draw the next phase line (PL RED, PL BLUE, ...).
    pub fn add_phase_line(&mut self, points: Vec<[f64; 2]>) {
        self.counts[0] += 1;
        let label = format!("PL {}", PL_NAMES[(self.counts[0] as usize - 1) % PL_NAMES.len()]);
        self.add_graphic(label, SimGraphic::PhaseLine { points });
    }

    /// Leave the planning phase (H-hour).
    pub fn execute(&mut self) {
        if self.planning {
            self.planning = false;
            self.paused = false;
            // Planned air requests go out now; the panel shows their real state from here.
            self.air_planned.clear();
            self.radio("EXECUTE. H-HOUR.".into());
        }
    }

    /// Score summary of a finished quick battle (plan QB-QUICK-BATTLE-WORKSHOP §6). Losses
    /// come from ground truth, as in the AAR, and only once the battle has ended; rounds fired
    /// from the player's own picture.
    pub fn score_lines(&self) -> Vec<String> {
        if self.ended.is_none() || self.scenario.generated.is_none() {
            return Vec::new();
        }
        let w = self.sim.truth();
        let names = self.sim.side_names();
        let lost = |s: u8| {
            let mine = |k: usize| w.side[k].0 == s && w.squad[k].is_none() && !w.support(k);
            let n = (0..w.len()).filter(|&k| mine(k)).count();
            let l = (0..w.len())
                .filter(|&k| mine(k) && matches!(w.condition[k], Condition::Destroyed | Condition::FirepowerKill))
                .count();
            (l, n)
        };
        let (a, an) = lost(0);
        let (b, bn) = lost(1);
        let exchange = if a > 0 { format!("{:.1}", b as f64 / a as f64) } else { "NO OWN LOSSES".into() };
        let pic = self.sim.perceived(self.side);
        let fired: u32 = pic.own.iter().map(|u| u.full_load.saturating_sub(u.ammo)).sum();
        let mut assists = self.scenario.assists.names();
        if self.ai_used {
            assists.push("AI COMMAND");
        }
        vec![
            format!(
                "VEHICLES LOST   {} {a}/{an}   {} {b}/{bn}   EXCHANGE {exchange}",
                names[0],
                names.get(1).map_or("", String::as_str)
            ),
            format!(
                "ROUNDS FIRED {fired}   LENGTH {:.0} MIN   ASSISTS {}",
                self.sim.time_s() / 60.0,
                if assists.is_empty() { "NONE".to_owned() } else { assists.join(", ") }
            ),
            // An operation battle has no SETUP (playtest 2026-12-09 M8).
            if self.scenario.generated.as_ref().is_some_and(|g| g.operation.is_some()) {
                String::new()
            } else {
                "SAME BATTLE AI AGAINST AI, MANY TIMES: SETUP, THEN RUN BATCH".into()
            },
        ]
    }

    pub fn open_aar(&mut self) {
        self.paused = true;
        let mut v = AarView::new(&self.recorder);
        v.source = self.replayed.map(|same| {
            if same {
                "REPLAY RE-SIMULATED: END STATE MATCHES THE RECORDING".to_owned()
            } else {
                "REPLAY RE-SIMULATED: END STATE DIFFERS FROM THE RECORDING (OTHER BUILD OR DATA)".to_owned()
            }
        });
        self.aar = Some(v);
    }

    /// A finished battle from its replay (TODO J6): the scenario re-simulated with the recorded
    /// orders, recorded for the AAR as if played, and the AAR open on its last moment.
    pub fn from_replay(
        replay: &sim::Replay,
        scenario: ScenarioDef,
        ds: Arc<DataSet>,
        map: Arc<BakedMap>,
    ) -> Result<Self, String> {
        let mut g = Self::new(scenario, ds, map)?;
        let (rec, same) = Recorder::replay(replay, &mut g.sim);
        g.recorder = rec;
        g.replayed = Some(same);
        g.planning = false;
        g.open_aar();
        Ok(g)
    }

    fn add_graphic(&mut self, label: String, kind: SimGraphic) {
        self.sim.submit_immediate(
            self.side,
            Command::AddGraphic { graphic: Graphic { id: 0, label: label.clone(), kind } },
        );
        self.radio(format!("GRAPHIC {label} DISTRIBUTED."));
        self.sim.settle();
    }

    pub fn issue_bp(&mut self, centre: [f64; 2], facing: f64) {
        if !self.on_map(centre) {
            self.radio(OFF_MAP.into());
            return;
        }
        let Some(p) = self.sel_platoon else { return };
        if std::mem::take(&mut self.append_tool) {
            let act = StepAction::OccupyBp { radius_m: self.bp_radius, facing, kind: PositionKind::HullDown };
            self.append_step(centre, Some(act));
            return;
        }
        self.draft.clear();
        self.remember_replaced(p);
        self.order(Command::OccupyPosition {
            platoon: p,
            centre,
            radius_m: self.bp_radius,
            facing,
            kind: PositionKind::HullDown,
        });
        self.bp_count += 1;
        let label = format!("BP {}", self.bp_count);
        let cs = self.platoon_cs(p);
        self.radio(format!("TO {cs}: OCCUPY {label}, HULL-DOWN, ORIENT {} MILS.", format::mils(facing)));
        self.graphics.retain(|g| g.platoon != Some(p));
        self.graphics.push(OrderGraphic {
            platoon: Some(p),
            unit: None,
            kind: GraphicKind::Bp { centre, radius: self.bp_radius, facing, label },
            acknowledged: false,
        });
    }

    /// Shift released: what was added with it goes out as one order.
    fn flush_quasi(&mut self) {
        if !self.draft.is_empty() {
            self.send_route();
        }
        if let Some(p) = self.quasi.take()
            && self.plan.as_ref().is_some_and(|d| d.platoon == p)
        {
            self.send_plan();
        }
    }

    /// Add a checkpoint (with an action) to the selected platoon's plan draft. A draft started
    /// here is the quasimode's own and goes out when Shift is released.
    fn append_step(&mut self, at: [f64; 2], act: Option<StepAction>) {
        let Some(p) = self.sel_platoon else { return };
        let fresh = !self.has_draft(p);
        self.plan_add_cp(at);
        if let Some(a) = act
            && let Some(s) = self.plan.as_mut().and_then(|d| d.plan.steps.last_mut())
        {
            s.actions.push(a);
        }
        if fresh && self.has_draft(p) {
            self.quasi = Some(p);
        }
    }

    /// Shift+right click: append a checkpoint to the platoon's orders (its plan, its route
    /// promoted to a plan, or a new one), or to a single vehicle's queued route.
    fn shift_append(&mut self, at: [f64; 2]) {
        if !self.on_map(at) {
            self.radio(OFF_MAP.into());
            return;
        }
        if self.sel_platoon.is_some() {
            self.append_step(at, None);
        } else if self.sel_unit.is_some() {
            self.draft.push(at);
        }
    }

    /// Shift+SMOKE: smoke screen at the last checkpoint. False = no checkpoint to put it at.
    fn append_smoke(&mut self) -> bool {
        let Some(p) = self.sel_platoon else { return false };
        let fresh = !self.has_draft(p);
        if !self.ensure_draft() || self.plan.as_ref().is_none_or(|d| d.plan.steps.is_empty()) {
            if fresh {
                self.plan = None;
            }
            return false;
        }
        if let Some(s) = self.plan.as_mut().and_then(|d| d.plan.steps.last_mut()) {
            s.actions.push(StepAction::SmokeScreen);
        }
        if fresh {
            self.quasi = Some(p);
        }
        true
    }

    fn select(&mut self, cam: &Camera, s: P2, single: bool, add: bool) {
        let hit = self
            .picture()
            .own
            .iter()
            .map(|u| {
                let p = cam.to_screen(u.pos);
                (u.id, u.platoon, (p[0] - s[0]).powi(2) + (p[1] - s[1]).powi(2))
            })
            .filter(|(_, _, d)| *d < 18.0 * 18.0)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        match hit {
            Some((_, Some(p), _)) if add && !single && self.sel_platoon.is_some_and(|prim| prim != p) => {
                self.also_of = self.sel_platoon;
                match self.also.iter().position(|a| *a == p) {
                    Some(i) => {
                        self.also.remove(i);
                    }
                    None => self.also.push(p),
                }
            }
            Some((id, p, _)) => {
                self.sel_unit = Some(id);
                self.sel_platoon = if single { None } else { p };
            }
            None => {
                self.sel_unit = None;
                self.sel_platoon = None;
            }
        }
    }

    /// Select the platoons that have a vehicle inside the screen rectangle; Shift adds to the
    /// current selection.
    fn box_select(&mut self, cam: &Camera, a: P2, b: P2, add: bool) {
        let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        let mut ps: Vec<PlatoonId> = Vec::new();
        for u in self.picture().own.iter().filter(|u| u.condition != Condition::Destroyed) {
            let s = cam.to_screen(u.pos);
            if let Some(p) = u.platoon
                && s[0] >= x0
                && s[0] <= x1
                && s[1] >= y0
                && s[1] <= y1
                && !ps.contains(&p)
            {
                ps.push(p);
            }
        }
        ps.sort();
        if add {
            let mut cur: Vec<PlatoonId> = self.sel_platoon.into_iter().chain(self.followers()).collect();
            for p in ps {
                if !cur.contains(&p) {
                    cur.push(p);
                }
            }
            ps = cur;
        }
        self.select_platoons(&ps);
    }

    /// Select `ps`: the first is the primary, the rest follow its orders.
    fn select_platoons(&mut self, ps: &[PlatoonId]) {
        let Some(&first) = ps.first() else { return };
        self.sel_platoon = Some(first);
        self.also = ps[1..].to_vec();
        self.also_of = Some(first);
        self.sel_unit = self.picture().platoon(first).and_then(|v| v.members.first().copied());
    }

    /// Ctrl+Shift+1..9 stores the selected platoons, Shift+1..9 selects them again.
    fn control_groups(&mut self, inp: &Input) {
        for k in 1..=9u8 {
            if !inp.shift || !inp.hit(Key::Num(k)) {
                continue;
            }
            let i = k as usize - 1;
            if inp.ctrl {
                if let Some(p) = self.sel_platoon {
                    let g: Vec<PlatoonId> = std::iter::once(p).chain(self.followers()).collect();
                    let names: Vec<String> = g.iter().map(|p| self.platoon_cs(*p)).collect();
                    self.radio(format!("CONTROL GROUP {k}: PLATOON {}.", names.join(" + ")));
                    self.groups[i] = g;
                }
            } else {
                let g: Vec<PlatoonId> =
                    self.groups[i].iter().copied().filter(|p| self.picture().platoon(*p).is_some()).collect();
                self.select_platoons(&g);
            }
        }
    }

    fn engage_at(&mut self, cam: &Camera, s: P2) {
        let Some(u) = self.sel_unit else { return };
        let c = self
            .picture()
            .live_contacts()
            .map(|c| {
                let p = cam.to_screen(c.pos);
                (c.id, (p[0] - s[0]).powi(2) + (p[1] - s[1]).powi(2))
            })
            .filter(|(_, d)| *d < 20.0 * 20.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((cid, _)) = c {
            self.order(Command::Engage { unit: u, contact: cid });
            self.radio("ENGAGE THAT TARGET.".into());
        }
    }

    fn eye_height(&self) -> f64 {
        self.sel_unit
            .and_then(|u| self.picture().unit(u))
            .and_then(|u| self.sim.data().vehicle(&u.vehicle_id))
            .map_or(2.3, |v| v.dimensions.sight_height_m.get())
    }

    fn viewshed(&self, at: [f64; 2]) -> (Vec<u8>, usize, usize, f64, f64, f64) {
        let map = self.sim.map();
        let g = Ground::new(map, &self.sim.data().terrain);
        let (step, radius) = (8.0, 3000.0);
        let (vs, ox, oy) = terrain::los::viewshed(&g, at, self.eye_height(), 2.4, radius, step);
        let (w, h) = (vs.w, vs.h);
        let mut rgba = vec![0u8; w * h * 4];
        for j in 0..h {
            for i in 0..w {
                let v = vs.get(i, j);
                let k = ((h - 1 - j) * w + i) * 4;
                // Beyond the radius is out of range, not hidden: clear, so the edge is a circle
                // (playtest 2026-12-09, low list).
                let (x, y) = (ox + (i as f64 + 0.5) * step - at[0], oy + (j as f64 + 0.5) * step - at[1]);
                let c: [u8; 4] = if x.hypot(y) > radius {
                    [0, 0, 0, 0]
                } else if v == 0 {
                    [60, 10, 10, 120]
                } else if v < 200 {
                    [140, 120, 40, 50]
                } else {
                    [0, 0, 0, 0]
                };
                rgba[k..k + 4].copy_from_slice(&c);
            }
        }
        (rgba, w, h, ox, oy, step)
    }

    fn los(&self, a: [f64; 2], b: [f64; 2]) -> (bool, f64) {
        let g = Ground::new(self.sim.map(), &self.sim.data().terrain);
        let s = terrain::los::sight(&g, a, self.eye_height(), b, &[2.4]);
        (s.any() && s.transmittance > 0.1, s.transmittance)
    }

    /// Terrain profile between the two LOS points with the sight line from eye to target top.
    fn draw_los_profile(&self, f: &mut Frame, cam: &Camera, a: [f64; 2], b: [f64; 2], colour: Rgba) {
        const N: usize = 96;
        let g = Ground::new(self.sim.map(), &self.sim.data().terrain);
        let hs: Vec<f64> = (0..=N)
            .map(|i| {
                let t = i as f64 / N as f64;
                g.height(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
            })
            .collect();
        let (eye, tgt) = (hs[0] + self.eye_height(), hs[N] + 2.4);
        let lo = hs.iter().copied().fold(eye.min(tgt), f64::min);
        let hi = hs.iter().copied().fold(eye.max(tgt), f64::max).max(lo + 5.0);
        let (w, h) = (360.0_f32, 110.0_f32);
        let (x, y) = ((cam.screen[0] - w) * 0.5, hud::band_y(cam.screen) - h - 12.0);
        f.rect(x - 6.0, y - 18.0, w + 12.0, h + 24.0, Rgba(14, 18, 20, 220));
        f.rect_lines(x - 6.0, y - 18.0, w + 12.0, h + 24.0, style::TEXT);
        let pt = |i: usize, z: f64| -> P2 { [x + w * i as f32 / N as f32, y + h - h * ((z - lo) / (hi - lo)) as f32] };
        for i in 0..N {
            f.line(pt(i, hs[i]), pt(i + 1, hs[i + 1]), 1.5, style::TEXT);
        }
        f.line(pt(0, eye), pt(N, tgt), 1.0, colour);
        let d = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        f.text(
            &format!("PROFILE {}  {:.0}-{:.0} M ELEV", format::distance(d), lo, hi),
            x,
            y - 14.0,
            style::FONT,
            style::TEXT,
        );
    }

    fn interp(&self, id: EntityId, pos: [f64; 2], heading: f64) -> ([f64; 2], f64) {
        let a = if self.paused { 1.0 } else { (self.acc / sim::DT).clamp(0.0, 1.0) };
        match self.prev.iter().find(|p| p.0 == id) {
            Some(&(_, pp, ph)) => {
                let dh = ai::drive::wrap(heading - ph);
                ([pp[0] + (pos[0] - pp[0]) * a, pp[1] + (pos[1] - pp[1]) * a], ph + dh * a)
            }
            None => (pos, heading),
        }
    }

    pub fn draw_world(&self, f: &mut Frame, cam: &Camera, mouse: P2) {
        if let Some(a) = &self.aar {
            self.draw_objectives(f, cam);
            a.draw_world(f, cam, &self.recorder);
            return;
        }
        let pic = self.picture();
        // Labels step down out of each other's way (objectives, BPs, contacts, units).
        let mut labels: Vec<P2> = Vec::new();
        self.draw_objectives_labelled(f, cam, &mut labels);
        let pl = self.last_phase_line().map(|g| g.id);
        for g in &pic.graphics {
            symbols::graphic(f, cam, g, Some(g.id) == pl && self.order_mode == OrderMode::OnEnemyCrossing);
        }
        for g in &self.graphics {
            match &g.kind {
                GraphicKind::Bp { centre, radius, facing, label } => {
                    symbols::battle_position(f, cam, *centre, *radius, *facing, "", g.acknowledged);
                    let a = cam.to_screen(*centre);
                    let y = free_label_y(&mut labels, a[0] + 6.0, a[1] + 6.0);
                    f.text(label, a[0] + 6.0, y, style::FONT, style::FRIENDLY);
                }
                // Sent, not yet received: dashed (DESIGN.md §10.3).
                GraphicKind::Route { points } => {
                    route_line(f, cam, points, style::ROUTE, true);
                    let skip = usize::from(points.len() > 1);
                    checkpoints(f, cam, &points[skip..], style::ROUTE);
                }
                // The selected platoon's is drawn with its ETAs below.
                GraphicKind::Plan { plan } => {
                    if let Some(p) = g.platoon.filter(|p| self.sel_platoon != Some(*p)) {
                        self.draw_sent_plan(f, cam, p, plan);
                    }
                }
            }
        }
        // While paused or planning, a thin line from each own platoon to where it is going: its
        // next route point, else the battle position it was sent to; the selected platoon's bright
        // (playtest 2026-12-09 M4).
        if self.paused || self.planning {
            for pv in &pic.platoons {
                let Some(from) = self.platoon_centre(pv.id) else { continue };
                let to = pv.waypoints.first().copied().or_else(|| {
                    self.graphics.iter().rev().find_map(|g| match (&g.kind, g.platoon) {
                        (GraphicKind::Bp { centre, .. }, Some(p)) if p == pv.id => Some(*centre),
                        _ => None,
                    })
                });
                let Some(to) = to else { continue };
                if ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2)).sqrt() < 50.0 {
                    continue;
                }
                let c = if self.sel_platoon == Some(pv.id) {
                    style::ROUTE
                } else {
                    Rgba(style::ROUTE.0, style::ROUTE.1, style::ROUTE.2, 70)
                };
                f.line(cam.to_screen(from), cam.to_screen(to), 1.0, c);
            }
        }
        // The selected platoon's plan: the draft being edited, else the plan it executes.
        self.draw_selected_plan(f, cam);
        // Platoon routes with checkpoints: solid while executing (DESIGN.md §10.3).
        for pv in &pic.platoons {
            let sel = self.sel_platoon == Some(pv.id);
            if pv.route.len() >= 2 {
                let c = if sel { style::ROUTE } else { Rgba(style::ROUTE.0, style::ROUTE.1, style::ROUTE.2, 90) };
                route_line(f, cam, &pv.route, c, false);
            }
            if sel || cam.mpp > AGGREGATE_MPP {
                checkpoints(f, cam, &pv.waypoints, style::ROUTE);
            }
        }
        // Single-vehicle routes (and slot routes of the selected platoon when zoomed in).
        for u in &pic.own {
            let detached = u.platoon.is_none() || self.sel_unit == Some(u.id) && self.sel_platoon.is_none();
            let slot = u.platoon.is_some() && u.platoon == self.sel_platoon && cam.mpp < 1.5;
            if u.route.len() >= 2 && (detached || slot) {
                route_line(f, cam, &u.route, style::ROUTE, false);
                f.circle_lines(cam.to_screen(*u.route.last().unwrap()), 4.0, style::ROUTE);
            }
        }
        // A single vehicle's queued route (Shift+right click), from the vehicle on.
        if !self.draft.is_empty() {
            let mut pts: Vec<[f64; 2]> = self.selection_centre().into_iter().collect();
            pts.extend(self.draft.iter().copied());
            route_line(f, cam, &pts, style::ROUTE_DRAFT, true);
            checkpoints(f, cam, &self.draft, style::ROUTE_DRAFT);
        }
        self.draw_ghost(f, cam);
        // Smoke: a translucent disc with an outline and a label once large enough to read.
        for c in &pic.smoke {
            let (p, r) = (cam.to_screen(c.pos), (c.radius / cam.mpp) as f32);
            f.circle(p, r.max(2.0), Rgba(150, 150, 150, (20.0 + 90.0 * c.strength) as u8));
            f.circle_lines(p, r.max(2.0), Rgba(190, 190, 190, (40.0 + 120.0 * c.strength) as u8));
            if r > 12.0 {
                f.text("SMOKE", p[0] - 16.0, p[1] - 5.0, style::FONT, Rgba(205, 205, 205, 190));
            }
        }
        // Bridges with an authored load class, when zoomed in (TERRAIN.md §5.2).
        if cam.mpp < 3.0 {
            for b in self.sim.map().bridges.iter().filter(|b| b.authored) {
                let p = cam.to_screen([b.centre[0] as f64, b.centre[1] as f64]);
                f.text(&format!("MLC {:.0}", b.mlc), p[0] + 8.0, p[1] + 6.0, style::FONT_S, style::TEXT);
            }
        }
        // Buildings collapsed to rubble (TODO D4): hatched over the footprint.
        for &id in &pic.collapsed_buildings {
            let Some(b) = self.sim.map().building(id) else { continue };
            let half = (b.footprint_m2 as f64).sqrt() / 2.0;
            let c = [b.centroid[0] as f64, b.centroid[1] as f64];
            let p0 = cam.to_screen([c[0] - half, c[1] + half]);
            let p1 = cam.to_screen([c[0] + half, c[1] - half]);
            let (w, h) = (p1[0] - p0[0], p1[1] - p0[1]);
            f.rect_lines(p0[0], p0[1], w, h, style::AMBER);
            let n = 4;
            for k in 1..n {
                let t = k as f32 / n as f32;
                f.line([p0[0] + w * t, p0[1]], [p0[0], p0[1] + h * t], 1.0, style::AMBER);
                f.line([p1[0] - w * t, p1[1]], [p1[0], p1[1] - h * t], 1.0, style::AMBER);
            }
            f.line([p0[0] + w, p0[1]], [p0[0], p0[1] + h], 1.0, style::AMBER);
            if w > 18.0 {
                f.text("RUBBLE", p1[0] + 3.0, p0[1], style::FONT_S, style::AMBER);
            }
        }
        // Obstacles the side knows (M8d): its own in the friendly colour, the enemy's hostile.
        for o in &pic.obstacles {
            symbols::obstacle(f, cam, o, if o.own { style::FRIENDLY } else { style::HOSTILE });
        }
        // Supply points (M8c).
        let sp_radius = self.sim.data().logistics.point_radius_m.get();
        for sp in &pic.supply_points {
            symbols::supply_point(f, cam, sp.pos, sp_radius, &sp.callsign, style::FRIENDLY);
        }
        if let Some(cp) = pic.collection_point {
            symbols::collection_point(f, cam, cp, style::FRIENDLY);
        }
        // Fire support: bursts fade over their 30 s life; a mission shows its aim point.
        for i in &pic.impacts {
            let age = (pic.time_s - i.time_s).clamp(0.0, 30.0);
            let a = (200.0 * (1.0 - age / 30.0)) as u8;
            let p = cam.to_screen(i.pos);
            let r = ((if i.smoke { 20.0 } else { 12.0 }) / cam.mpp) as f32;
            f.circle_lines(p, r.max(3.0), Rgba(250, 200, 120, a));
            if age < 1.5 && !i.smoke {
                f.circle(p, r.max(3.0), Rgba(250, 220, 160, a));
            }
        }
        for b in &pic.fire_support {
            if let sim::view::BatteryStatus::Mission { at, kind, .. } = b.status {
                let p = cam.to_screen(at);
                f.circle_lines(p, 8.0, style::AMBER);
                f.line([p[0] - 12.0, p[1]], [p[0] + 12.0, p[1]], 1.0, style::AMBER);
                f.line([p[0], p[1] - 12.0], [p[0], p[1] + 12.0], 1.0, style::AMBER);
                f.text(
                    &format!("{} {}", b.callsign, fire_kind_short(kind)),
                    p[0] + 12.0,
                    p[1] - 14.0,
                    style::FONT_S,
                    style::AMBER,
                );
            }
        }
        // Shots this side knows about.
        for s in &pic.shots {
            let age = (pic.time_s - s.time_s).clamp(0.0, 4.0);
            let a = (255.0 * (1.0 - age / 4.0)) as u8;
            let c = if s.own { Rgba(170, 220, 240, a) } else { Rgba(240, 150, 120, a) };
            f.line(cam.to_screen(s.from), cam.to_screen(s.to), 1.0, c);
            if s.hit && age < 1.0 {
                f.circle(cam.to_screen(s.to), 3.0, Rgba(250, 230, 160, a));
            }
        }
        // Contacts.
        for c in &pic.contacts {
            let p = cam.to_screen(c.pos);
            let age = pic.time_s - c.last_report_s;
            let fade = if age > 60.0 { 110 } else { 255 };
            let infantry = c.kind == Some(sim::view::ContactKind::Infantry);
            let truck = c.kind == Some(sim::view::ContactKind::Supply);
            let label = match (&c.type_name, c.level) {
                (Some(t), _) => t.clone(),
                (None, ContactLevel::Recognised) if infantry => "INF".into(),
                (None, ContactLevel::Recognised) if truck => "TRUCK".into(),
                (None, ContactLevel::Recognised) => "TANK".into(),
                (None, _) => "UNK".into(),
            };
            let hostile = Rgba(style::HOSTILE.0, style::HOSTILE.1, style::HOSTILE.2, fade);
            if c.kind == Some(sim::view::ContactKind::Emitter) {
                // A radio fixed by direction finding: nothing has been seen there (E9).
                symbols::df_fix(f, p, (DF_FIX_ERROR_M / cam.mpp) as f32, hostile);
                let name = c.type_name.as_deref().unwrap_or("EMITTER").trim_end_matches(" (DF)");
                f.text(
                    &format!("DF FIX {name} {}", format::age(age)),
                    p[0] + 18.0,
                    free_label_y(&mut labels, p[0] + 18.0, p[1] - 5.0),
                    style::FONT,
                    hostile,
                );
                continue;
            }
            let heli = c.kind == Some(sim::view::ContactKind::RotaryWing);
            let label = match (c.airborne(), c.type_name.is_some()) {
                (true, false) if heli => "HELO".into(),
                (true, false) => "JET".into(),
                _ => label,
            };
            match c.level {
                _ if c.airborne() => symbols::aircraft(f, p, hostile, false, heli),
                ContactLevel::Detected => symbols::unknown_frame(f, p, Rgba(214, 196, 110, fade)),
                _ if infantry => symbols::hostile_infantry(f, p, hostile, symbols::SQUAD_SCALE),
                _ if truck => symbols::hostile_supply(f, p, hostile),
                _ => symbols::hostile_armour(f, p, hostile),
            }
            if c.anti_armour && c.level > ContactLevel::Detected {
                symbols::anti_armour(f, p, hostile, symbols::SQUAD_SCALE, false);
            }
            if c.destroyed {
                symbols::destroyed(f, p, Rgba(220, 200, 180, fade));
            }
            let tag = if age > 60.0 { format!("{label} LKP {:.0}S", age) } else { label };
            f.text(
                &tag,
                p[0] + 18.0,
                free_label_y(&mut labels, p[0] + 18.0, p[1] - 5.0),
                style::FONT,
                Rgba(style::HOSTILE.0, style::HOSTILE.1, style::HOSTILE.2, fade),
            );
        }
        // After ENDEX: wrecks and last-seen contacts the picture has aged out (M10), dimmed, from
        // the side's own reports (fog of war holds).
        if self.ended.is_some() && self.show_wrecks {
            let dim = Rgba(style::HOSTILE.0, style::HOSTILE.1, style::HOSTILE.2, 90);
            for c in self.contacts_kept.values().filter(|c| !pic.contacts.iter().any(|x| x.id == c.id)) {
                if c.airborne() || c.kind == Some(sim::view::ContactKind::Emitter) {
                    continue;
                }
                let p = cam.to_screen(c.pos);
                if c.kind == Some(sim::view::ContactKind::Infantry) {
                    symbols::hostile_infantry(f, p, dim, symbols::SQUAD_SCALE);
                } else if c.level == ContactLevel::Detected {
                    symbols::unknown_frame(f, p, Rgba(214, 196, 110, 90));
                } else {
                    symbols::hostile_armour(f, p, dim);
                }
                let tag = if c.destroyed {
                    symbols::destroyed(f, p, Rgba(220, 200, 180, 110));
                    format!("WRECK {}", c.type_name.as_deref().unwrap_or(""))
                } else {
                    format!("LAST SEEN {}", format::clock(self.scenario.start_time_s as f64 + c.last_report_s))
                };
                f.text(
                    tag.trim_end(),
                    p[0] + 18.0,
                    free_label_y(&mut labels, p[0] + 18.0, p[1] - 5.0),
                    style::FONT,
                    dim,
                );
            }
        }
        // Enemy batteries located by radar, with the age of the location (F14).
        // Newest first; an older location of the same position (within the merge distance) is
        // left out, so repeated locations of one battery show as one marker with the latest age.
        let mut shown: Vec<[f64; 2]> = Vec::new();
        for b in pic.located_batteries.iter().rev() {
            if shown.iter().any(|q| (q[0] - b.pos[0]).hypot(q[1] - b.pos[1]) < LOCATION_MERGE_M) {
                continue;
            }
            shown.push(b.pos);
            let age = (pic.time_s - b.time_s).max(0.0);
            let fade = if age > LOCATION_STALE_S { 110 } else { 255 };
            let c = Rgba(style::HOSTILE.0, style::HOSTILE.1, style::HOSTILE.2, fade);
            let p = cam.to_screen(b.pos);
            symbols::located_battery(f, p, (LOCATION_ERROR_M / cam.mpp) as f32, c);
            f.text(
                &format!("BTRY (RADAR) {}", format::age(age)),
                p[0] + 18.0,
                free_label_y(&mut labels, p[0] + 18.0, p[1] - 5.0),
                style::FONT,
                c,
            );
        }
        // Own aircraft and their task graphics (AIR AS8).
        self.draw_air(f, cam);
        // Own units: individual vehicles, or platoon symbols when zoomed out.
        let aggregate = cam.mpp > AGGREGATE_MPP;
        let mut drawn_platoons = Vec::new();
        for u in &pic.own {
            if aggregate && let Some(pid) = u.platoon {
                if drawn_platoons.contains(&pid) {
                    continue;
                }
                drawn_platoons.push(pid);
                let Some(pv) = pic.platoon(pid) else { continue };
                let members: Vec<_> = pv
                    .members
                    .iter()
                    .filter_map(|m| pic.unit(*m))
                    .filter(|m| m.condition != Condition::Destroyed)
                    .collect();
                if members.is_empty() {
                    continue;
                }
                let cx = members.iter().map(|m| m.pos[0]).sum::<f64>() / members.len() as f64;
                let cy = members.iter().map(|m| m.pos[1]).sum::<f64>() / members.len() as f64;
                let p = cam.to_screen([cx, cy]);
                if members.iter().any(|m| m.cargo.is_some()) {
                    symbols::friendly_supply(f, p, style::FRIENDLY);
                } else if members.iter().any(|m| self.is_recovery_vehicle(m)) {
                    symbols::friendly_recovery(f, p, style::FRIENDLY);
                } else {
                    symbols::friendly_armour(f, p, style::FRIENDLY);
                }
                symbols::echelon_platoon(f, p, style::FRIENDLY);
                f.text(
                    &format!("{} ({})", pv.callsign, members.len()),
                    p[0] + 16.0,
                    free_label_y(&mut labels, p[0] + 16.0, p[1] - 5.0),
                    style::FONT,
                    style::FRIENDLY,
                );
                if self.sel_platoon == Some(pid) {
                    symbols::selection(f, p);
                }
                continue;
            }
            let followers = self.followers();
            let (pos, hdg) = self.interp(u.id, u.pos, u.heading);
            let mut p = cam.to_screen(pos);
            let squad = u.squad.as_ref();
            // A squad standing by its carrier is drawn beside it, with a leader line, so the
            // two symbols do not sit on each other (playtest 2026-12-09, low list).
            if let Some(c) = squad
                .filter(|s| s.posture != sim::view::SquadPosture::Mounted)
                .and_then(|s| s.carrier)
                .and_then(|c| pic.unit(c))
            {
                let q = cam.to_screen(c.pos);
                if (q[0] - p[0]).hypot(q[1] - p[1]) < 14.0 {
                    let moved = [q[0] - 18.0, q[1] + 16.0];
                    f.line(p, moved, 1.0, Rgba(style::FRIENDLY.0, style::FRIENDLY.1, style::FRIENDLY.2, 120));
                    p = moved;
                }
            }
            if squad.is_some_and(|s| s.posture == sim::view::SquadPosture::Mounted) {
                continue; // inside its carrier, which shows the troops aboard
            }
            if let Some(s) = squad {
                if cam.mpp < 0.6 {
                    // The ground the squad's men are spread over.
                    f.circle_lines(
                        p,
                        (15.0 / cam.mpp) as f32,
                        Rgba(style::FRIENDLY.0, style::FRIENDLY.1, style::FRIENDLY.2, 90),
                    );
                }
                symbols::friendly_infantry(f, p, style::FRIENDLY, symbols::SQUAD_SCALE);
                if s.anti_armour.iter().any(|w| w.missile) {
                    symbols::anti_armour(f, p, style::FRIENDLY, symbols::SQUAD_SCALE, true);
                }
                symbols::echelon_squad(f, p, 6.5, style::FRIENDLY);
                if s.ineffective {
                    symbols::damaged(f, p, style::AMBER);
                }
            } else {
                if cam.mpp < 0.6 {
                    symbols::hull(f, cam, pos, hdg, u.turret, 7.9, 3.7, style::FRIENDLY);
                }
                if u.cargo.is_some() {
                    symbols::friendly_supply(f, p, style::FRIENDLY);
                } else if self.is_recovery_vehicle(u) {
                    symbols::friendly_recovery(f, p, style::FRIENDLY);
                } else {
                    symbols::friendly_armour(f, p, style::FRIENDLY);
                }
            }
            match u.condition {
                Condition::Destroyed => symbols::destroyed(f, p, style::FRIENDLY),
                Condition::MobilityKill | Condition::FirepowerKill => symbols::damaged(f, p, style::AMBER),
                Condition::Operational => {}
            }
            if u.speed > 0.3 {
                symbols::heading_staff(f, p, hdg, 14.0, style::FRIENDLY);
            } else if squad.is_none() && u.condition != Condition::Destroyed {
                symbols::heading_staff(f, p, hdg, 6.0, style::FRIENDLY);
            }
            // Squads show men fit; carriers the men aboard.
            let aboard: u8 = pic
                .own
                .iter()
                .filter_map(|q| q.squad.as_ref())
                .filter(|q| q.carrier == Some(u.id) && q.posture == sim::view::SquadPosture::Mounted)
                .map(|q| q.strength.0)
                .sum();
            let tag = match squad {
                Some(s) => format!("{} {}/{}", u.callsign, s.strength.0, s.strength.1),
                None if aboard > 0 => format!("{} +{aboard}", u.callsign),
                None => u.callsign.clone(),
            };
            let y = free_label_y(&mut labels, p[0] + 16.0, p[1] - 5.0);
            f.text(&tag, p[0] + 16.0, y, style::FONT, style::FRIENDLY);
            let selected = self.sel_unit == Some(u.id)
                || (self.sel_platoon.is_some() && u.platoon == self.sel_platoon)
                || u.platoon.is_some_and(|p| followers.contains(&p));
            if selected {
                symbols::selection(f, p);
            }
        }
        #[cfg(feature = "debug-truth")]
        self.draw_truth(f, cam);
        self.draw_tool(f, cam, mouse);
    }

    fn draw_tool(&self, f: &mut Frame, cam: &Camera, mouse: P2) {
        self.draw_hold_ring(f);
        if let Some(at) = self.viewshed_at {
            let p = cam.to_screen(at);
            f.circle_lines(p, 6.0, style::AMBER);
            f.line([p[0] - 9.0, p[1]], [p[0] + 9.0, p[1]], 1.0, style::AMBER);
            f.line([p[0], p[1] - 9.0], [p[0], p[1] + 9.0], 1.0, style::AMBER);
        }
        if let Some(a) = self.drag
            && self.tool == Tool::None
            && (a[0] - mouse[0]).abs().max((a[1] - mouse[1]).abs()) > BOX_MIN_PX
        {
            f.rect_lines(
                a[0].min(mouse[0]),
                a[1].min(mouse[1]),
                (a[0] - mouse[0]).abs(),
                (a[1] - mouse[1]).abs(),
                style::SELECT,
            );
        }
        if let Some(r) = self.reticle
            && !matches!(self.tool, Tool::None | Tool::Viewshed)
        {
            let p = cam.to_screen(r);
            f.line([p[0] - 12.0, p[1]], [p[0] + 12.0, p[1]], 1.0, style::TEXT);
            f.line([p[0], p[1] - 12.0], [p[0], p[1] + 12.0], 1.0, style::TEXT);
        }
        match &self.tool {
            Tool::Move => {
                if let Some(c) = self.selection_centre() {
                    route_line(f, cam, &[c, cam.to_world(mouse)], style::ROUTE_DRAFT, true);
                }
                f.circle_lines(mouse, 6.0, style::ROUTE_DRAFT);
            }
            Tool::SmokeRound => {
                f.circle_lines(mouse, 12.0, style::TEXT);
                f.circle_lines(mouse, 4.0, style::TEXT);
            }
            Tool::BuildObstacle { .. } => self.draw_build_tool(f, cam, mouse),
            Tool::RequestAir { ea, .. } => {
                if let Some(c) = ea {
                    let (q, r) = (cam.to_screen(*c), (air::EA_RADIUS_M / cam.mpp) as f32);
                    f.circle_lines(q, r, style::AMBER);
                    f.text("EA", q[0] - 6.0, q[1] - 6.0, style::FONT_S, style::AMBER);
                    f.line(q, mouse, 1.0, style::FRIENDLY);
                    f.circle_lines(mouse, 10.0, style::FRIENDLY);
                } else {
                    f.circle_lines(mouse, 12.0, style::AMBER);
                    f.line([mouse[0] - 16.0, mouse[1]], [mouse[0] + 16.0, mouse[1]], 1.0, style::AMBER);
                    f.line([mouse[0], mouse[1] - 16.0], [mouse[0], mouse[1] + 16.0], 1.0, style::AMBER);
                }
            }
            Tool::CallFire | Tool::AdjustFire => {
                let r = (35.0 / cam.mpp) as f32;
                f.circle_lines(mouse, r.max(8.0), style::AMBER);
                f.circle_lines(mouse, 3.0, style::AMBER);
            }
            Tool::Engage => {
                f.circle_lines(mouse, 10.0, style::HOSTILE);
                f.line([mouse[0] - 14.0, mouse[1]], [mouse[0] + 14.0, mouse[1]], 1.0, style::HOSTILE);
                f.line([mouse[0], mouse[1] - 14.0], [mouse[0], mouse[1] + 14.0], 1.0, style::HOSTILE);
            }
            Tool::BattlePosition { centre } => {
                let c = centre.unwrap_or_else(|| cam.to_world(mouse));
                let facing = centre.map_or(0.0, |c| ai::drive::bearing(c, cam.to_world(mouse)));
                symbols::battle_position(f, cam, c, self.bp_radius, facing, "BP", false);
            }
            Tool::Graphic { kind, points } => {
                let m = cam.to_world(mouse);
                match kind {
                    DrawKind::PhaseLine if !points.is_empty() => {
                        let mut pts: Vec<P2> = points.iter().map(|&p| cam.to_screen(p)).collect();
                        pts.push(mouse);
                        for w in pts.windows(2) {
                            f.line(w[0], w[1], 1.5, style::EDIT_CURSOR);
                        }
                    }
                    DrawKind::Objective if !points.is_empty() => {
                        let r =
                            (((m[0] - points[0][0]).powi(2) + (m[1] - points[0][1]).powi(2)).sqrt() / cam.mpp) as f32;
                        f.circle_lines(cam.to_screen(points[0]), r, style::EDIT_CURSOR);
                    }
                    _ => f.circle_lines(mouse, 4.0, style::EDIT_CURSOR),
                }
            }
            Tool::Los { a: Some(a), b, result } => {
                let b = b.unwrap_or_else(|| cam.to_world(mouse));
                let c = match result {
                    Some((true, _)) => Rgba(120, 220, 140, 255),
                    Some((false, _)) => Rgba(230, 110, 100, 255),
                    None => style::EDIT_CURSOR,
                };
                f.line(cam.to_screen(*a), cam.to_screen(b), 1.5, c);
                let d = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
                let txt = match result {
                    Some((ok, t)) => format!(
                        "{} {} {} MILS  SEEN THROUGH {:.0} %",
                        if *ok { "LOS" } else { "NO LOS" },
                        format::distance(d),
                        format::mils(ai::drive::bearing(*a, b)),
                        t * 100.0
                    ),
                    None => format!("{} {} MILS", format::distance(d), format::mils(ai::drive::bearing(*a, b))),
                };
                let s = cam.to_screen(b);
                f.text(&txt, s[0] + 8.0, s[1] + 6.0, style::FONT, c);
                if result.is_some() {
                    self.draw_los_profile(f, cam, *a, b, c);
                }
            }
            _ => {}
        }
    }

    #[cfg(feature = "debug-truth")]
    fn draw_truth(&self, f: &mut Frame, cam: &Camera) {
        let w = self.sim.truth();
        for k in 0..w.len() {
            if w.side[k] != self.side {
                let p = cam.to_screen(w.transform[k].pos);
                f.circle_lines(p, 9.0, Rgba(255, 60, 200, 255));
                f.text(
                    &format!("{} [TRUTH]", w.callsign[k]),
                    p[0] + 12.0,
                    p[1] + 6.0,
                    style::FONT,
                    Rgba(255, 60, 200, 255),
                );
            }
        }
    }

    /// Prompt for the active tool or draft (shown under the top bar).
    fn prompt(&self) -> String {
        let n = self.draft.len();
        match &self.tool {
            Tool::None if n > 0 => format!("ROUTE: {n} POINT(S). SHIFT+RIGHT CLICK ADDS, RELEASE SHIFT TO SEND"),
            Tool::None => String::new(),
            Tool::Move => "MOVE: CLICK DESTINATION   (RIGHT CLICK / ESC CANCEL)".into(),
            Tool::Engage => "ENGAGE: CLICK A CONTACT   (RIGHT CLICK / ESC CANCEL)".into(),
            Tool::CallFire => format!(
                "CALL FOR FIRE ({}): CLICK THE TARGET   Y {}   (RIGHT CLICK / ESC CANCEL)",
                fire_kind_name(self.fire_kind),
                self.fire_kind_cycle()
            ),
            Tool::AdjustFire => {
                "ADJUST FIRE: CLICK WHERE THE LAST ROUNDS SHOULD HAVE LANDED   (RIGHT CLICK / ESC CANCEL)".into()
            }
            Tool::SmokeRound => "SMOKE ROUND: CLICK THE AIM POINT   (RIGHT CLICK / ESC CANCEL)".into(),
            Tool::BattlePosition { centre: None } => "BATTLE POSITION: CLICK CENTRE   [ ] RADIUS".into(),
            Tool::BattlePosition { .. } => "BATTLE POSITION: CLICK THREAT DIRECTION".into(),
            Tool::OccupyBuilding => "OCCUPY BUILDING: CLICK A BUILDING   (RIGHT CLICK / ESC CANCEL)".into(),
            Tool::Viewshed => "VIEWSHED: CLICK OBSERVER POINT   (V / ESC CLOSE)".into(),
            Tool::Los { .. } => "LINE OF SIGHT: CLICK TWO POINTS".into(),
            Tool::Graphic { kind: DrawKind::PhaseLine, .. } => {
                "PHASE LINE: CLICK POINTS, ENTER TO FINISH   BKSP UNDO   ESC CANCEL".into()
            }
            Tool::Graphic { kind: DrawKind::Objective, .. } => "OBJECTIVE: CLICK CENTRE, THEN EDGE".into(),
            Tool::Graphic { kind: DrawKind::Trp, .. } => "TARGET REFERENCE POINT: CLICK POINTS".into(),
            Tool::PlanCp => {
                "PLAN: CLICK TO ADD CPS   DRAG A CP TO MOVE   RMB A CP OR LEG: SETTINGS   ENTER SEND   ESC STOP ADDING"
                    .into()
            }
            Tool::PlanPick { pick, .. } => format!("PLAN: {}   (RIGHT CLICK / ESC CANCEL)", pick.prompt()),
            Tool::MoveGraphic { .. } => "MOVE GRAPHIC: CLICK ITS NEW POSITION   (RIGHT CLICK / ESC CANCEL)".into(),
            Tool::RequestAir { .. } => self.air_prompt(),
            Tool::BuildObstacle { .. } => self.build_prompt(),
        }
    }

    fn state_text(&self) -> (String, Rgba) {
        if self.planning {
            ("PLANNING".into(), style::AMBER)
        } else if self.paused {
            (self.pause_reason.map_or("PAUSED".into(), |why| format!("PAUSED · {why}")), style::AMBER)
        } else if let Some(why) = self.hold_reason() {
            (format!("PAUSED · {why}"), style::AMBER)
        } else {
            (format!("RUNNING X{}", SPEEDS[self.speed]), style::TEXT)
        }
    }

    /// Every clickable control of game mode, laid out for this screen size.
    pub fn buttons(&self, screen: P2) -> Vec<Button<GameAction>> {
        let mut out = Vec::new();
        let aar = self.aar.is_some();
        // Top bar: time control.
        let mut bar = Vec::new();
        if !aar {
            if self.planning {
                bar.push(
                    Button::new(Rect::new(0.0, 0.0, 0.0, 0.0), Look::Bar, "EXECUTE", GameAction::Execute)
                        .key("ENTER")
                        .tip("END PLANNING: START THE CLOCK (H-HOUR)")
                        .colour(style::AMBER),
                );
            } else {
                let label = if self.paused { "RESUME" } else { "PAUSE" };
                bar.push(
                    Button::new(Rect::new(0.0, 0.0, 0.0, 0.0), Look::Bar, label, GameAction::Pause)
                        .key("SPACE")
                        .tip("PAUSE / RESUME (ORDERS CAN BE GIVEN WHILE PAUSED)")
                        .active(self.paused),
                );
            }
            for (k, x) in SPEEDS.iter().enumerate() {
                bar.push(
                    Button::new(Rect::new(0.0, 0.0, 0.0, 0.0), Look::Bar, format!("X{x}"), GameAction::Speed(k))
                        .key(["1", "2", "3", "4"][k])
                        .tip(format!("TIME COMPRESSION X{x}"))
                        .active(self.speed == k),
                );
            }
        }
        // A fixed slot as wide as its widest label, so the bar does not shift with the label or
        // between scenarios; NO PLAN (dimmed) where the side has no commander AI (PT2 H2).
        let ai_slot = Rect::new(0.0, 0.0, hud::text_w("AI CMD ON", style::FONT_S) + 16.0, 0.0);
        if !self.sim.has_commander(self.side) {
            bar.push(
                Button::new(ai_slot, Look::Bar, "NO PLAN", GameAction::AutoCommander)
                    .tip("THIS SCENARIO HAS NO COMMANDER AI FOR YOUR SIDE")
                    .enabled(false),
            );
        } else {
            let on = self.sim.ai_on(self.side);
            bar.push(
                Button::new(
                    ai_slot,
                    Look::Bar,
                    if on {
                        "AI CMD ON"
                    } else if self.ai_armed {
                        "AI CMD?"
                    } else {
                        "AI CMD"
                    },
                    GameAction::AutoCommander,
                )
                .key("F9")
                .tip("HAND YOUR WHOLE SIDE TO ITS COMMANDER AI (PRESS TWICE), OR TAKE IT BACK; SHOWN WITH THE ASSISTS")
                .active(on || self.ai_armed),
            );
        }
        bar.push(
            Button::new(Rect::new(0.0, 0.0, 0.0, 0.0), Look::Bar, "MATRIX", GameAction::Matrix)
                .key("CTRL+M")
                .tip("EXECUTION MATRIX: EACH PLATOON'S CHECKPOINTS BY PHASE (H-HOUR, THEN EACH CODE WORD)")
                .active(self.matrix_shown),
        );
        bar.push(
            Button::new(Rect::new(0.0, 0.0, 0.0, 0.0), Look::Bar, "AAR", GameAction::Aar)
                .key("F8")
                .tip("AFTER-ACTION REVIEW: REPLAY THE BATTLE WITH GROUND TRUTH")
                .active(aar),
        );
        hud::bar_row(&mut out, 190.0, bar);
        if aar {
            return out;
        }

        // Platoon roster (left).
        for (k, (label, value, act, sel)) in self.roster().into_iter().enumerate() {
            let r = Rect::new(8.0, TOP_H + 26.0 + k as f32 * 24.0, ROSTER_W - 4.0, 22.0);
            out.push(
                Button::new(r, Look::Row, label, act)
                    .value(value)
                    .active(sel)
                    .colour(style::FRIENDLY)
                    .tip("SELECT (CLICK AGAIN TO CENTRE THE MAP)")
                    .key("TAB"),
            );
        }

        // Air support and code words in use (left, under the roster and fire support).
        out.extend(self.air_buttons(self.roster().len() as f32));
        out.extend(self.code_buttons(self.roster().len() as f32));

        // Selection panel: member rows select a single vehicle.
        let (_, _, rows, _) = self.info(screen);
        out.extend(rows);

        out.extend(self.strip_buttons(screen));

        // Command card.
        for (i, b) in self.card() {
            let mut b = b;
            b.r = hud::card_cell(screen, i);
            out.push(b);
        }
        out
    }

    /// Roster rows: (label, value, action, selected).
    fn roster(&self) -> Vec<(String, String, GameAction, bool)> {
        let pic = self.picture();
        let mut rows = Vec::new();
        for pv in &pic.platoons {
            let alive = pv.members.iter().filter_map(|m| pic.unit(*m)).filter(|u| u.condition != Condition::Destroyed);
            let n = alive.count();
            let mut task = pv.task.replace("BATTLE POSITION", "BP");
            if self.has_draft(pv.id) {
                task = format!("DRAFT · {task}");
            }
            if let Some(w) = self.supply_warning(pv) {
                task = format!("{w} · {task}");
            }
            if pv.jammed {
                task = format!("JAMMED · {task}");
            }
            rows.push((
                format!("{} PLT  {}/{}", pv.callsign, n, pv.members.len()),
                task,
                GameAction::SelectPlatoon(pv.id),
                self.sel_platoon == Some(pv.id) || self.followers().contains(&pv.id),
            ));
        }
        for u in pic.own.iter().filter(|u| u.platoon.is_none()) {
            rows.push((
                u.callsign.clone(),
                short_task(u),
                GameAction::SelectUnit(u.id),
                self.sel_unit == Some(u.id) && self.sel_platoon.is_none(),
            ));
        }
        rows
    }

    /// Roster warning when a platoon is at the side's resupply thresholds (doctrine `logistics`,
    /// as the commander AI uses them: the platoon's rounds against its full load, its emptiest
    /// tank's fuel): "AMMO", "FUEL" or "AMMO FUEL", then "LOW".
    fn supply_warning(&self, pv: &sim::view::PlatoonView) -> Option<String> {
        let lg = self.sim.doctrine(self.side)?.logistics.as_ref()?;
        let pic = self.picture();
        let alive: Vec<&OwnUnit> = pv
            .members
            .iter()
            .filter_map(|m| pic.unit(*m))
            .filter(|u| u.condition != Condition::Destroyed && u.squad.is_none())
            .collect();
        let full: u32 = alive.iter().map(|u| u.full_load).sum();
        let ammo =
            full > 0 && (alive.iter().map(|u| u.ammo).sum::<u32>() as f64 / full as f64) < lg.ammo_threshold.get();
        let fuel = alive.iter().any(|u| u.fuel_fraction < lg.fuel_threshold.get());
        match (ammo, fuel) {
            (false, false) => None,
            (true, false) => Some("AMMO LOW".into()),
            (false, true) => Some("FUEL LOW".into()),
            (true, true) => Some("AMMO FUEL LOW".into()),
        }
    }

    /// Command card cells (index, button), StarCraft-style: a fixed 5 × 3 grid, with a
    /// sub-card while a route, phase line or battle position is being placed.
    fn card(&self) -> Vec<(usize, Button<GameAction>)> {
        let z = Rect::new(0.0, 0.0, 0.0, 0.0);
        let b = |label: &str, c: Cmd| Button::new(z, Look::Card, label, GameAction::Cmd(c));
        let sel = self.addressee().is_some();
        let plt = self.sel_platoon.is_some();
        let cancel = (7, b("CANCEL", Cmd::Cancel).key("ESC").tip("CANCEL (RIGHT CLICK ALSO CANCELS)"));
        let timing = match self.order_mode {
            OrderMode::Now => "NOW".to_owned(),
            OrderMode::OnEnemyCrossing => {
                format!("ON {}", self.last_phase_line().map_or("PL ?".into(), |g| g.label.clone()))
            }
            OrderMode::InFiveMinutes => "AT +5 MIN".into(),
        };
        let technique = || {
            b("TECHNIQUE", Cmd::Technique)
                .key("T")
                .value(self.posture_value(Posture::Technique))
                .enabled(plt)
                .tip("MOVEMENT TECHNIQUE: TRAVELING / TRAVELING OVERWATCH / BOUNDING OVERWATCH (LIST)")
        };
        let contingency = || {
            b("TIMING", Cmd::Contingency).key("K").value(timing.clone()).active(self.order_mode != OrderMode::Now).tip(
                "NEXT ORDER ONLY: NOW / WHEN ENEMY CROSSES THE LAST PHASE LINE / IN 5 MIN (RESETS TO NOW AFTER THAT ORDER)",
            )
        };
        if !self.draft.is_empty() {
            let n = self.draft.len();
            return vec![
                (
                    0,
                    b("SEND", Cmd::Send)
                        .key("ENTER")
                        .value(format!("{n} PTS"))
                        .enabled(n > 0)
                        .tip("SEND THE ROUTE: LAST POINT IS THE DESTINATION"),
                ),
                (1, b("UNDO PT", Cmd::UndoPoint).key("BKSP").enabled(n > 0).tip("REMOVE THE LAST POINT")),
                (2, technique()),
                (3, contingency()),
                cancel,
            ];
        }
        if let Tool::Graphic { kind: DrawKind::PhaseLine, points } = &self.tool
            && !points.is_empty()
        {
            return vec![
                (0, b("FINISH", Cmd::Send).key("ENTER").enabled(points.len() >= 2).tip("FINISH THE PHASE LINE")),
                (1, b("UNDO PT", Cmd::UndoPoint).key("BKSP").tip("REMOVE THE LAST POINT")),
                cancel,
            ];
        }
        if let Tool::RequestAir { .. } = self.tool {
            return self.air_card();
        }
        if let Tool::BattlePosition { .. } = self.tool {
            let r = format!("{:.0} M", self.bp_radius);
            return vec![
                (0, b("RADIUS -", Cmd::RadiusDown).key("[").value(r.clone()).tip("SMALLER BATTLE POSITION")),
                (1, b("RADIUS +", Cmd::RadiusUp).key("]").value(r).tip("LARGER BATTLE POSITION")),
                (3, contingency()),
                cancel,
            ];
        }
        let is = |t: &Tool| std::mem::discriminant(&self.tool) == std::mem::discriminant(t);
        let gfx = |k: DrawKind| matches!(&self.tool, Tool::Graphic { kind, .. } if *kind == k);
        let orders = format!("ORDERS · {}", self.scope_text(false));
        let posture = format!("POSTURE · {}", self.scope_text(true));
        let cells = vec![
            (
                0,
                b("MOVE", Cmd::Move)
                    .key("M")
                    .value("R-CLICK")
                    .enabled(sel)
                    .active(is(&Tool::Move))
                    .tip("MOVE TO A POINT (OR RIGHT CLICK THE MAP; SHIFT ADDS A CHECKPOINT)"),
            ),
            (1, {
                let resume = self.addressee().is_some_and(|to| self.shown_held(to));
                if resume {
                    b("RESUME", Cmd::Halt).key("H").value("ROUTE HELD").tip("CONTINUE THE HALTED ROUTE OR BP ORDER")
                } else {
                    b("HALT", Cmd::Halt)
                        .key("H")
                        .enabled(sel)
                        .tip("HALT IN PLACE (KEEPS THE ROUTE: PRESS AGAIN TO RESUME)")
                }
            }),
            (2, if self.squads_selected() {
                b("OCCUPY BLDG", Cmd::BattlePosition)
                    .key("B")
                    .value("CLICK")
                    .active(self.tool == Tool::OccupyBuilding)
                    .tip("SQUADS OCCUPY A BUILDING: CLICK IT (OR RIGHT CLICK IT); THEY ENTER BY ITS DOORS, AS MANY AS ITS FLOOR AREA HOLDS")
            } else {
                b("BATTLE POS", Cmd::BattlePosition)
                    .key("B")
                    .value(format!("{:.0} M", self.bp_radius))
                    .enabled(plt)
                    .active(is(&Tool::BattlePosition { centre: None }))
                    .tip("OCCUPY A BATTLE POSITION HULL-DOWN: CLICK CENTRE, THEN THREAT DIRECTION (SHIFT ADDS IT TO THE ORDERS)")
            }),
            (
                3,
                b("ENGAGE", Cmd::Engage)
                    .key("A")
                    .value("CTRL+R-CLK")
                    .enabled(self.sel_unit.is_some())
                    .active(is(&Tool::Engage))
                    .tip("SELECTED TANK ENGAGES A CONTACT (PLATOONS DISTRIBUTE FIRE THEMSELVES)"),
            ),
            (
                4,
                b("REVERSE", Cmd::Reverse)
                    .key("D")
                    .enabled(sel)
                    .tip("BACK UP 100 M IN REVERSE, HULL AND GUN STILL FACING THE SAME WAY (OUT OF A POSITION, AWAY FROM A THREAT)"),
            ),
            (
                5,
                b("BREAK CONT", Cmd::BreakContact)
                    .key("X")
                    .enabled(plt)
                    .tip("SMOKE AND WITHDRAW THE PLATOON AWAY FROM THE NEAREST KNOWN THREAT"),
            ),
            (
                6,
                b("SMOKE", Cmd::Smoke)
                    .key("Z")
                    .value(self.addressee().map_or(String::new(), |to| format!("{} SALVOS", self.smoke_salvos(to))))
                    .enabled(self.addressee().is_some_and(|to| self.smoke_salvos(to) > 0))
                    .tip("FIRE SMOKE GRENADES TOWARDS THE NEAREST KNOWN THREAT (CREWS ALSO SCREEN WHEN FIRED UPON)"),
            ),
            (
                7,
                b("PLAN", Cmd::Plan)
                    .key("P")
                    .value(
                        self.sel_platoon.and_then(|p| self.picture().platoon(p)?.plan.as_ref()).map_or(
                            String::new(),
                            |v| {
                                format!(
                                    "CP {}/{}",
                                    v.plan.index_of(v.cursor_id).map_or(0, |i| i + 1),
                                    v.plan.steps.len()
                                )
                            },
                        ),
                    )
                    .enabled(plt)
                    .active(self.tool == Tool::PlanCp)
                    .tip("CHECKPOINT PLAN: LEFT CLICKS ADD CPS WITH LEG SETTINGS, ACTIONS, WAITS (CODE WORDS) AND BRANCHES; ENTER SENDS"),
            ),
            (
                8,
                b("FORMATION", Cmd::Formation)
                    .key("F")
                    .value(self.posture_value(Posture::Formation))
                    .enabled(plt)
                    .tip("PLATOON FORMATION (LIST; WITH A CP SELECTED, THAT LEG ONLY)"),
            ),
            (9, technique()),
            (
                10,
                b("MOVE SPEED", Cmd::Speed)
                    .key("S")
                    .value(self.posture_value(Posture::Speed))
                    .enabled(sel)
                    .tip("MARCH SPEED: MAX OR A DOCTRINE SPEED (LIST; WITH A CP SELECTED, THAT LEG ONLY)"),
            ),
            (
                11,
                b("WEAPONS", Cmd::Weapons)
                    .key("W")
                    .value(self.posture_value(Posture::Weapons))
                    .enabled(sel)
                    .tip("WEAPONS CONTROL: FREE / TIGHT / HOLD (LIST)"),
            ),
            (
                12,
                b("ON CONTACT", Cmd::OnContact)
                    .key("C")
                    .value(self.posture_value(Posture::OnContact))
                    .enabled(plt)
                    .tip("REACTION TO CONTACT: DRILL (HALT) / CONTINUE / HASTY POSITION / BREAK CONTACT (LIST; WITH A CP SELECTED, THAT LEG ONLY)"),
            ),
            (
                13,
                b("AMMO", Cmd::Ammo)
                    .key("Q")
                    .value(self.posture_value(Posture::Ammo))
                    .enabled(sel)
                    .tip("AMMUNITION TYPE: AUTO (BY TARGET CLASS) OR HELD ON ONE TYPE (LIST)"),
            ),
            (15, {
                let t = self.troops_order();
                let recoverable = self.sel_platoon.map_or(0, |p| {
                    self.recovery_platoons(p).iter().filter(|s| s.2).count()
                });
                if t.is_none() && recoverable > 0 {
                    // No troops to order, and a vehicle to tow: this cell recovers it.
                    b("RECOVER", Cmd::Recover)
                        .key("O")
                        .value(if recoverable == 1 { String::new() } else { "CHOOSE".into() })
                        .tip("RECOVER THIS PLATOON'S IMMOBILISED VEHICLES WITH A RECOVERY PLATOON: IT TOWS THEM TO THE UMCP")
                } else {
                let label = if t.is_some_and(|t| t.1) { "MOUNT" } else { "DISMOUNT" };
                b(label, Cmd::Dismount)
                    .key("U")
                    .value(t.map_or(String::new(), |t| format!("{} SQD", t.2)))
                    .enabled(t.is_some())
                    .tip("DISMOUNT THE CARRIERS' SQUADS (CARRIERS HALT FOR THE RAMP DRILL, SQUADS TAKE UP SECURITY), OR MOUNT THEM AGAIN (SQUADS WALK BACK AND BOARD)")
                }
            }),
            (14, if self.engineer_platoon().is_some() {
                let building = self
                    .sel_platoon
                    .and_then(|p| self.picture().platoon(p))
                    .filter(|pv| pv.task.starts_with("BUILDING"))
                    .map(|pv| pv.task.trim_start_matches("BUILDING OBSTACLE").trim().to_owned());
                b("BUILD OBST", Cmd::BuildObstacle)
                    .key("E")
                    .value(building.unwrap_or_default())
                    .active(matches!(self.tool, Tool::BuildObstacle { .. }))
                    .tip("ENGINEERS BUILD AN OBSTACLE: CHOOSE THE KIND, THEN CLICK EACH END OF THE LINE; THE SQUADS WORK FROM THEIR SIDE AND REPORT WHEN IT IS DONE")
            } else if self.bridge_platoon().is_some() {
                let busy = self.sel_platoon.and_then(|p| self.picture().platoon(p)).is_some_and(|pv| pv.task.contains("BRIDGE"));
                b("RETRIEVE BR", Cmd::RetrieveBridge)
                    .key("E")
                    .active(busy)
                    .tip("THE BRIDGE LAYER TAKES ITS BRIDGE BACK UP FROM THE NEARER END ONCE NO VEHICLE IS ON IT (ABOUT 10 MIN), READY TO LAY IT AGAIN")
            } else {
                let state = self.addressee().and_then(|to| self.engine_smoke(to));
                b("ENG SMOKE", Cmd::EngineSmoke)
                    .key("E")
                    .value(match state {
                        Some(true) => "ON",
                        Some(false) => "OFF",
                        None => "",
                    })
                    .enabled(state.is_some())
                    .active(state == Some(true))
                    .tip("EXHAUST SMOKE BEHIND MOVING VEHICLES (TOGGLE)")
            }),
            (
                16,
                b("SMOKE RND", Cmd::SmokeRound)
                    .key("N")
                    .value(format!("{} RDS", self.smoke_rounds(self.addressee())))
                    .enabled(self.smoke_rounds(self.addressee()) > 0)
                    .active(is(&Tool::SmokeRound))
                    .tip("FIRE TANK-GUN SMOKE ROUNDS AT A POINT (BLINDS OBSERVERS ON A DISTANT POSITION)"),
            ),
            (17, {
                let (label, n) = match (self.fire_kind, self.fire_battery()) {
                    (FireKind::He, Some(b)) => ("HE", b.he_rounds),
                    (FireKind::Smoke, Some(b)) => ("SMOKE", b.smoke_rounds),
                    (FireKind::Mines, Some(b)) => ("MINES", b.mine_rounds),
                    _ => ("", 0),
                };
                b("CALL FIRE", Cmd::CallFire)
                    .key("Y")
                    .value(if label.is_empty() { String::new() } else { format!("{label} {n}") })
                    .enabled(self.fire_battery().is_some_and(|_| n > 0))
                    .active(self.tool == Tool::CallFire)
                    .tip("CALL FOR FIRE ON A POINT: ARTILLERY BATTERY, FDC DELAY, THEN SHOT / SPLASH / ROUNDS COMPLETE (Y AGAIN: HE / SMOKE / MINES)")
            }),
            (
                18,
                b("ADJUST", Cmd::AdjustFire)
                    .key("J")
                    .enabled(self.last_burst().is_some() && self.fire_battery().is_some())
                    .active(self.tool == Tool::AdjustFire)
                    .tip(feedback::adjust_tip(self.last_burst().is_some(), self.fire_battery().is_some())),
            ),
            (19, contingency()),
            (
                20,
                b("GRAPHICS", Cmd::Graphics)
                    .key("G")
                    .value("LIST")
                    .active(gfx(DrawKind::PhaseLine) || gfx(DrawKind::Objective) || gfx(DrawKind::Trp))
                    .tip("CONTROL MEASURES: PHASE LINE (ALSO A TRIGGER REFERENCE), OBJECTIVE, TARGET REFERENCE POINTS (LIST)"),
            ),
            (
                21,
                b("VIEWSHED", Cmd::Viewshed)
                    .key("V")
                    .active(self.tool == Tool::Viewshed)
                    .tip("SHOW WHAT CAN BE SEEN FROM A POINT"),
            ),
            (
                22,
                b("LOS", Cmd::Los)
                    .key("L")
                    .active(is(&Tool::Los { a: None, b: None, result: None }))
                    .tip("LINE OF SIGHT BETWEEN TWO POINTS"),
            ),
            (23, {
                let sp = self.sel_platoon.and_then(|p| self.resupply_point(p));
                let sources = self.sel_platoon.map_or(Vec::new(), |p| self.resupply_sources(p));
                let open = sources.iter().filter(|s| s.2).count();
                let trucks = sources.iter().any(|s| matches!(s.0, ResupplySource::Trucks(_)));
                b("RESUPPLY", Cmd::Resupply)
                    .key("R")
                    .value(match open {
                        0 => String::new(),
                        1 => match sources.iter().find(|s| s.2).map(|s| s.0) {
                            Some(ResupplySource::Trucks(t)) => self.platoon_cs(t),
                            _ => sp.map_or(String::new(), |sp| sp.callsign.clone()),
                        },
                        _ => "CHOOSE".into(),
                    })
                    .enabled(open > 0)
                    .tip(match sp {
                        Some(sp) if self.sel_platoon.is_some_and(|p| self.is_truck_platoon(p)) => format!(
                            "RELOAD THE TRUCKS AT A SUPPLY POINT: THEY DRIVE THERE, REFUEL, TAKE ON A FULL LOAD AS FAR AS THE POINT HOLDS IT AND HOLD ({}: {})",
                            sp.callsign,
                            stock_text(sp)
                        ),
                        _ if trucks => "RESUPPLY AT A SUPPLY POINT (SERVICE STATION: THE PLATOON DRIVES THERE) OR BY THE SUPPLY TRUCKS (TAILGATE: THE TRUCKS COME TO THE PLATOON, WHICH HOLDS IN ITS POSITIONS)".into(),
                        Some(sp) => format!(
                            "SERVICE-STATION RESUPPLY AT THE NEAREST SUPPLY POINT: THE PLATOON DRIVES THERE, IS SERVED A FEW VEHICLES AT A TIME, REPORTS AND HOLDS ({}: {})",
                            sp.callsign,
                            stock_text(sp)
                        ),
                        None if self.picture().supply_points.is_empty() => {
                            "SERVICE-STATION RESUPPLY AT A SUPPLY POINT (THIS SIDE HAS NONE)".into()
                        }
                        None => "SERVICE-STATION RESUPPLY AT THE NEAREST SUPPLY POINT (SELECT A PLATOON)".into(),
                    })
            }),
        ];
        let unarmed = self.unarmed_selected();
        cells
            .into_iter()
            .filter(|(i, _)| !(unarmed && matches!(i, 2 | 3 | 11 | 13)))
            .map(|(i, mut btn)| {
                let group = match i / hud::CARD_COLS {
                    0 => &orders,
                    1 => &posture,
                    _ => "FIRES / SUPPORT / STAFF",
                };
                btn.tip = format!("{group}: {}", btn.tip);
                (i, btn)
            })
            .collect()
    }

    /// Who a card order goes to and when: ("1", "NOW"), or the selected checkpoint's leg.
    fn scope_lines(&self, posture: bool) -> [String; 2] {
        let scope = if posture { self.posture_scope(Posture::Weapons) } else { self.addressee().map(Scope::Now) };
        match scope {
            None => ["NO".into(), "SELECTION".into()],
            Some(Scope::Now(to)) => [self.addressee_cs(to), "NOW".into()],
            Some(Scope::Leg(p, id)) => {
                let n = self.shown_plan().and_then(|(_, pl, ..)| pl.index_of(id)).map_or(0, |i| i + 1);
                [self.platoon_cs(p), format!("LEG CP {n}")]
            }
        }
    }

    fn scope_text(&self, posture: bool) -> String {
        self.scope_lines(posture).join(" ")
    }

    /// Selection panel (top right): frame, header lines, member rows (and the DATA button),
    /// footer lines. A single vehicle gets a full status card; a platoon a summary and one row
    /// per vehicle.
    #[allow(clippy::type_complexity)]
    fn info(&self, screen: P2) -> (Rect, Vec<(String, Rgba)>, Vec<Button<GameAction>>, Vec<(String, Rgba)>) {
        const W: f32 = 320.0;
        const LINE: f32 = 18.0;
        let (x, y) = (screen[0] - W - 6.0, TOP_H + 6.0);
        let pic = self.picture();
        let mut head: Vec<(String, Rgba)> = Vec::new();
        let mut rows = Vec::new();
        let mut members = Vec::new();
        let mut back_to: Option<(PlatoonId, String)> = None;
        if let Some(pv) = self.sel_platoon.and_then(|p| pic.platoon(p)) {
            members = pv.members.iter().filter_map(|m| pic.unit(*m)).collect();
            let mut types: Vec<(String, usize)> = Vec::new();
            for u in &members {
                let name = type_name(u);
                match types.iter_mut().find(|(n, _)| *n == name) {
                    Some(t) => t.1 += 1,
                    None => types.push((name, 1)),
                }
            }
            let types: Vec<String> = types.iter().map(|(n, k)| format!("{k}× {n}")).collect();
            head.push((format!("PLATOON {}   {}", pv.callsign, types.join(", ")), style::FRIENDLY));
            head.push((pv.task.clone(), style::TEXT));
            head.push((
                format!(
                    "FORM {}   TECH {}   SPEED {}",
                    format_formation(self.shown_formation(pv.id).unwrap_or(pv.formation)),
                    short_technique(self.shown_technique(pv.id).unwrap_or(pv.technique)),
                    self.speed_shown(self.shown_speed(Addressee::Platoon(pv.id)).unwrap_or(pv.speed_limit))
                ),
                style::TEXT_DIM,
            ));
            if !pv.waypoints.is_empty() {
                head.push((
                    format!(
                        "ROUTE {} CP, DEST GRID {}",
                        pv.waypoints.len() - 1,
                        format::grid(*pv.waypoints.last().unwrap())
                    ),
                    style::TEXT_DIM,
                ));
            }
            let squads: Vec<&sim::view::SquadView> = members.iter().filter_map(|u| u.squad.as_ref()).collect();
            if !squads.is_empty() {
                let (fit, est): (u32, u32) =
                    squads.iter().fold((0, 0), |a, s| (a.0 + s.strength.0 as u32, a.1 + s.strength.1 as u32));
                let effective = squads.iter().filter(|s| !s.ineffective && s.strength.0 > 0).count();
                let aboard = squads.iter().filter(|s| s.posture == sim::view::SquadPosture::Mounted).count();
                head.push((
                    format!("MEN {fit}/{est}   EFFECTIVE {effective}/{}   MOUNTED {aboard}", squads.len()),
                    if fit < est { style::AMBER } else { style::TEXT },
                ));
            }
            let up = members.iter().filter(|u| u.condition == Condition::Operational).count();
            let rounds: u32 = members.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.ammo).sum();
            let fuel = members
                .iter()
                .filter(|u| u.condition != Condition::Destroyed)
                .map(|u| u.fuel_fraction)
                .fold(f64::INFINITY, f64::min);
            let fuel = if fuel.is_finite() { format!("{:.0} %", fuel * 100.0) } else { "-".into() };
            let full: u32 = members.iter().filter(|u| u.condition != Condition::Destroyed).map(|u| u.full_load).sum();
            // Supply trucks: cargo instead of guns (M8c tailgate resupply).
            let cargo: Vec<&sim::view::CargoView> = members
                .iter()
                .filter(|u| u.condition != Condition::Destroyed)
                .filter_map(|u| u.cargo.as_ref())
                .collect();
            let trucks = members.iter().any(|u| u.cargo.is_some());
            if trucks {
                let rds: u32 = cargo.iter().flat_map(|c| &c.rounds).map(|r| r.1).sum();
                let litres: f64 = cargo.iter().map(|c| c.fuel_l).sum();
                let smoke: u32 = cargo.iter().map(|c| c.smoke_salvos).sum();
                head.push((
                    format!("UP {up}/{}   CARGO {rds} RDS   {litres:.0} L   SMOKE SALVOS {smoke}", members.len()),
                    if up < members.len() { style::AMBER } else { style::TEXT },
                ));
            }
            if let Some(by) = pv.resupply_by {
                let n = |s: ServiceStage| members.iter().filter(|u| u.service == Some(s)).count();
                head.push((
                    format!(
                        "RESUPPLY BY {}: {} SERVED, {} WAITING, {} DONE",
                        self.platoon_cs(by),
                        n(ServiceStage::Served),
                        n(ServiceStage::Waiting) + n(ServiceStage::ToPoint),
                        n(ServiceStage::Done)
                    ),
                    style::AMBER,
                ));
            }
            // Recovery (M8c): what is immobilised and where it is in the recovery.
            let mkills: Vec<&&OwnUnit> = members.iter().filter(|u| u.condition == Condition::MobilityKill).collect();
            if !mkills.is_empty() {
                let parts: Vec<String> = mkills
                    .iter()
                    .map(|u| format!("{} {}", u.callsign, recovery_text(u.recovery).unwrap_or("AWAITING ORDER".into())))
                    .collect();
                let by = self.recovery_platoons(pv.id);
                let hint = match by.iter().find(|s| s.2) {
                    Some(_) if mkills.iter().any(|u| u.recovery.is_none()) => "   RECOVER (O)",
                    _ => "",
                };
                head.push((format!("M-KILL {}{hint}", parts.join(" · ")), style::AMBER));
            }
            if squads.is_empty() && !trucks {
                head.push((
                    format!("UP {up}/{}   MAIN GUN {rounds}/{full} RDS   LOWEST FUEL {fuel}", members.len()),
                    if up < members.len() { style::AMBER } else { style::TEXT },
                ));
            }
            if let Some(sp) = pv.resupply_at.and_then(|id| pic.supply_points.iter().find(|sp| sp.id == id)) {
                let n = |s: ServiceStage| members.iter().filter(|u| u.service == Some(s)).count();
                head.push((
                    format!(
                        "RESUPPLY AT {}: {} SERVED, {} QUEUED, {} DONE",
                        sp.callsign,
                        n(ServiceStage::Served),
                        n(ServiceStage::Waiting) + n(ServiceStage::ToPoint),
                        n(ServiceStage::Done)
                    ),
                    style::AMBER,
                ));
                if sp.unlimited {
                    head.push((format!("{} STOCK UNLIMITED", sp.callsign), style::TEXT_DIM));
                } else {
                    head.push((
                        format!("{} LEFT   {:.0} L   SMOKE SALVOS {}", sp.callsign, sp.fuel_l, sp.smoke_salvos),
                        style::TEXT_DIM,
                    ));
                    let rounds: Vec<String> =
                        sp.rounds.iter().map(|(l, n)| format!("{} {n}", l.to_uppercase())).collect();
                    head.push((
                        format!("  {}", if rounds.is_empty() { "NO ROUNDS".into() } else { rounds.join(" · ") }),
                        style::TEXT_DIM,
                    ));
                }
            }
        } else if let Some(u) = self.sel_unit.and_then(|id| pic.unit(id)) {
            head = self.unit_card(u, pic);
            if let Some(p) = u.platoon {
                back_to = Some((p, self.platoon_cs(p)));
            }
        } else {
            head.push(("NO UNIT SELECTED".into(), style::TEXT_DIM));
            head.push(("CLICK A UNIT OR A PLATOON IN THE ROSTER".into(), style::TEXT_DIM));
        }
        if self.sel_unit.is_some() {
            rows.push(
                Button::new(Rect::new(x + W - 64.0, y + 5.0, 58.0, 20.0), Look::Bar, "DATA", GameAction::VehicleData)
                    .key("I")
                    .tip("VEHICLE DATA AND SOURCES (DATABASE)"),
            );
        }
        let mut cy = y + 8.0 + head.len() as f32 * LINE + 4.0;
        // While a plan is edited its step list takes the vehicle rows' place.
        if self.plan.is_some() {
            members.clear();
        }
        for m in members {
            let label = match &m.squad {
                // A destroyed vehicle's speed and rounds mean nothing (the value says DESTROYED).
                _ if m.condition == Condition::Destroyed => m.callsign.clone(),
                Some(s) => format!("{:<5} {}/{} MEN {}", m.callsign, s.strength.0, s.strength.1, s.posture.label()),
                None => match &m.cargo {
                    Some(c) => format!(
                        "{:<5} {:>3} KM/H CARGO {} RDS {:.0} L",
                        m.callsign,
                        format::kmh(m.speed),
                        c.rounds.iter().map(|r| r.1).sum::<u32>(),
                        c.fuel_l
                    ),
                    None => format!("{:<5} {:>3} KM/H {:>3} RDS", m.callsign, format::kmh(m.speed), m.ammo),
                },
            };
            rows.push(
                Button::new(Rect::new(x + 6.0, cy, W - 12.0, 20.0), Look::Row, label, GameAction::SelectUnit(m.id))
                    .value(short_task(m))
                    .colour(condition_colour(m.condition))
                    .active(self.sel_unit == Some(m.id) && self.sel_platoon.is_none())
                    .tip("SELECT THIS VEHICLE ALONE: FULL STATUS (CLICK AGAIN TO CENTRE)"),
            );
            cy += 22.0;
        }
        let (plan_rows, ny) = self.plan_rows(x, cy, W);
        rows.extend(plan_rows);
        cy = ny;
        if let Some((p, cs)) = back_to {
            rows.push(
                Button::new(
                    Rect::new(x + 6.0, cy, W - 12.0, 20.0),
                    Look::Row,
                    format!("PLATOON {cs}"),
                    GameAction::SelectPlatoon(p),
                )
                .value("SELECT")
                .colour(style::FRIENDLY)
                .tip("SELECT THE WHOLE PLATOON"),
            );
            cy += 22.0;
        }
        let mut foot: Vec<(String, Rgba)> = Vec::new();
        let (trigger_rows, ny) = self.trigger_rows(x, cy, W, &mut foot);
        rows.extend(trigger_rows);
        cy = ny;
        foot.push((
            format!("CONTACTS {}   KILLS {}", pic.live_contacts().count(), self.kills_seen.len()),
            style::TEXT_DIM,
        ));
        // Beside the second line when open, as the first can be as wide as the panel.
        let toggle = |label: &'static str, row: f32| {
            let r = Rect::new(x + W - 64.0, y + 5.0 + row * 22.0, 58.0, 20.0);
            Button::new(r, Look::Bar, label, GameAction::ToggleInfo)
        };
        if self.info_hidden {
            // The map under the panel is clickable again; hotkeys and the plan still work.
            head.truncate(1);
            let show = toggle("SHOW", 0.0).tip("SHOW THE SELECTION PANEL");
            return (Rect::new(x, y, W, 8.0 + LINE + 8.0), head, vec![show], Vec::new());
        }
        rows.push(toggle("HIDE", 1.0).tip("FOLD THIS PANEL TO REACH THE MAP UNDER IT"));
        let h = cy - y + 4.0 + foot.len() as f32 * LINE + 6.0;
        (Rect::new(x, y, W, h), head, rows, foot)
    }

    /// The side's name for code word `word` (its doctrine pack's list).
    pub fn code_word_name(&self, word: u8) -> String {
        self.sim
            .doctrine(self.side)
            .and_then(|d| d.code_words.get(word as usize).cloned())
            .unwrap_or_else(|| format!("WORD {}", word + 1))
    }

    /// Status card of one own squad (plan M8B-INFANTRY §7): strength, posture, ammunition.
    fn squad_card(&self, u: &OwnUnit, s: &sim::view::SquadView, pic: &PerceivedWorld) -> Vec<(String, Rgba)> {
        let row = |k: &str, v: String| format!("{k:<8} {v}");
        let mut out = vec![(format!("{}   {}", u.callsign, s.type_name), style::FRIENDLY)];
        let state = match (u.condition, s.ineffective) {
            (Condition::Destroyed, _) => "DESTROYED",
            (_, true) => "COMBAT-INEFFECTIVE",
            _ => "EFFECTIVE",
        };
        let c = if s.strength.0 < s.strength.1 { style::AMBER } else { style::TEXT };
        out.push((format!("{state}   MEN {}/{}", s.strength.0, s.strength.1), c));
        let mut posture = s.posture.label().to_owned();
        if let Some(cs) = s.carrier.and_then(|c| pic.unit(c)).map(|c| c.callsign.clone()) {
            posture = if s.posture == sim::view::SquadPosture::Mounted {
                format!("{posture} IN {cs}")
            } else {
                format!("{posture} (CARRIER {cs})")
            };
        }
        out.push((row("POSTURE", posture), style::TEXT));
        out.push((row("TASK", short_task(u)), style::TEXT));
        out.push((row("GRID", format!("{}   HDG {}", format::grid8(u.pos), format::mils(u.heading))), style::TEXT));
        out.push((row("SPEED", format!("{} KM/H", format::kmh(u.speed))), style::TEXT));
        out.push((row("AMMO", format!("{} BURSTS   WEAPONS {}", s.bursts, weapons_str(u.weapons))), style::TEXT));
        // Rockets and missiles left (plan M8B-AT-TEAMS §7).
        if !s.anti_armour.is_empty() {
            let at: Vec<String> = s.anti_armour.iter().map(|w| format!("{} {}", w.name, w.rounds)).collect();
            let empty = s.anti_armour.iter().all(|w| w.rounds == 0);
            out.push((row("AT", at.join("   ")), if empty { style::AMBER } else { style::TEXT }));
        }
        let sup = if u.suppression > 0.6 {
            "PINNED"
        } else if u.suppression > 0.3 {
            "UNDER FIRE"
        } else {
            "-"
        };
        out.push((row("FIRE", sup.to_owned()), if u.suppression > 0.3 { style::AMBER } else { style::TEXT_DIM }));
        out
    }

    /// Status card of one own vehicle: what its crew reports (own units are reported exactly).
    fn unit_card(&self, u: &OwnUnit, pic: &PerceivedWorld) -> Vec<(String, Rgba)> {
        if let Some(s) = &u.squad {
            return self.squad_card(u, s, pic);
        }
        let ds = self.sim.data();
        let def = ds.vehicle(&u.vehicle_id);
        let year = self.scenario.date.0;
        let mut out = vec![(format!("{}   {}", u.callsign, u.vehicle_name), style::FRIENDLY)];
        let state = match u.condition {
            Condition::Operational => "OPERATIONAL",
            Condition::MobilityKill => "MOBILITY KILL",
            Condition::FirepowerKill => "FIREPOWER KILL",
            Condition::Destroyed => "DESTROYED",
        };
        let crew_c = if u.crew.0 < u.crew.1 { style::AMBER } else { condition_colour(u.condition) };
        out.push((format!("{state}   CREW {}/{}", u.crew.0, u.crew.1), crew_c));
        let row = |k: &str, v: String| format!("{k:<8} {v}");
        let mut task = short_task(u);
        if let (Task::Set, Some(n)) = (&u.task, &u.position_note)
            && !task.contains(n.as_str())
        {
            task = format!("{task} · {n}");
        }
        out.push((row("TASK", task), style::TEXT));
        out.push((row("GRID", format!("{}   HDG {}", format::grid8(u.pos), format::mils(u.heading))), style::TEXT));
        // Ordered limit: the vehicle's own move, else its platoon's march speed.
        let limit = u.speed_limit.or_else(|| u.platoon.and_then(|p| pic.platoon(p)).and_then(|v| v.speed_limit));
        let top = match (limit, def) {
            (Some(l), _) => format!(" (LIMIT {})", format::kmh(l)),
            (None, Some(d)) => format!(" (ROAD {})", format::kmh(d.mobility.max_speed_road_mps.get())),
            _ => String::new(),
        };
        out.push((row("SPEED", format!("{} KM/H{top}", format::kmh(u.speed))), style::TEXT));
        let litres =
            def.map_or(String::new(), |d| format!("   {:.0} L", u.fuel_fraction * d.mobility.fuel_capacity_l.get()));
        let fuel_c = if u.fuel_fraction < 0.25 { style::AMBER } else { style::TEXT };
        out.push((row("FUEL", format!("{:.0} %{litres}", u.fuel_fraction * 100.0)), fuel_c));
        if let Some((name, wrecked)) = &u.kit {
            let (text, c) =
                if *wrecked { (format!("{name} (WRECKED)"), style::AMBER) } else { (name.clone(), style::TEXT) };
            out.push((row("KIT", text), c));
        }
        let load = u.full_load;
        let gun = match (u.condition, u.gun) {
            (Condition::FirepowerKill | Condition::Destroyed, _) => "OUT OF ACTION",
            (_, GunActivity::Ready) => "READY",
            (_, GunActivity::Laying) => "LAYING",
            (_, GunActivity::Lasing) => "LASING",
            (_, GunActivity::Reloading) => "RELOADING",
        };
        let ammo_c = if load > 0 && u.ammo * 4 < load { style::AMBER } else { style::TEXT };
        let held = u.ammo_selected.as_deref().map_or("AUTO".to_owned(), |k| format!("HOLD {k}"));
        if let Some(c) = &u.cargo {
            out.push((row("CARGO FUEL", format!("{:.0} L   SMOKE SALVOS {}", c.fuel_l, c.smoke_salvos)), style::TEXT));
            let list: Vec<String> = c.rounds.iter().map(|(l, n)| format!("{} {n}", l.to_uppercase())).collect();
            out.push((
                row("CARGO ROUNDS", if list.is_empty() { "NONE".into() } else { list.join(" · ") }),
                style::TEXT,
            ));
        } else if def.is_some_and(|d| d.recovery.is_some()) {
            let tow = def.and_then(|d| d.recovery.as_ref()).expect("checked");
            out.push((
                row(
                    "TOW GEAR",
                    format!(
                        "{} KM/H TO {:.0} T",
                        format::kmh(tow.tow_speed_mps.get()),
                        tow.rated_tow_kg.get() / 1000.0
                    ),
                ),
                style::TEXT,
            ));
        } else {
            out.push((row("MAIN GUN", format!("{}/{load} RDS   {gun}", u.ammo)), ammo_c));
        }
        if let Some(t) = recovery_text(u.recovery) {
            out.push((row("RECOVERY", t), style::AMBER));
        }
        if !u.rounds.is_empty() {
            let list: Vec<String> = u.rounds.iter().map(|(l, n)| format!("{l} {n}")).collect();
            out.push((row("ROUNDS", list.join(" · ")), style::TEXT));
            out.push((row("AMMO SEL", held), style::TEXT));
        }
        if def.is_some_and(|d| d.armour.era.is_some()) {
            out.push((
                row("ERA", format!("{} TILES", u.era_left)),
                if u.era_left == 0 { style::AMBER } else { style::TEXT },
            ));
        }
        out.push((
            row("TURRET", format!("{}   WEAPONS {}", format::mils(u.turret), weapons_str(u.weapons))),
            style::TEXT,
        ));
        let has_smoke = def.is_some_and(|d| d.smoke_launcher.is_some() || d.engine_smoke.is_some());
        if has_smoke {
            let engine = match u.engine_smoke {
                Some(true) => "   ENGINE SMOKE ON",
                Some(false) => "   ENGINE SMOKE OFF",
                None => "",
            };
            out.push((row("SMOKE", format!("{} SALVOS{engine}", u.smoke_salvos)), style::TEXT));
        }
        let target = u.target.and_then(|c| pic.contact(c)).map_or("NONE".to_owned(), |c| {
            let what = match (&c.type_name, c.level) {
                (Some(t), _) => t.clone(),
                (None, ContactLevel::Recognised) if c.kind == Some(sim::view::ContactKind::Infantry) => {
                    "INFANTRY".into()
                }
                (None, ContactLevel::Recognised) => "TANK".into(),
                (None, _) => "UNKNOWN".into(),
            };
            let d = ((c.pos[0] - u.pos[0]).powi(2) + (c.pos[1] - u.pos[1]).powi(2)).sqrt();
            format!("{what}, {} DIR {}", format::distance(d), format::mils(ai::drive::bearing(u.pos, c.pos)))
        });
        out.push((row("TARGET", target), if u.target.is_some() { style::HOSTILE } else { style::TEXT_DIM }));
        let mut kinds: Vec<&str> = Vec::new();
        for s in def.iter().flat_map(|d| d.sensors.iter()).filter(|s| s.in_service.contains(year)) {
            let k = match s.kind {
                sim_data::SensorKind::Optical => "DAY",
                sim_data::SensorKind::NightChannel => "NIGHT",
                sim_data::SensorKind::Thermal => "THERMAL",
            };
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        let sights = kinds.join(" · ");
        if u.sights_degraded {
            out.push((row("SIGHTS", format!("DAMAGED ({sights})")), style::AMBER));
        } else {
            out.push((row("SIGHTS", sights), style::TEXT));
        }
        out
    }

    /// Panels that block map clicks (besides buttons and the top bar).
    pub fn panels(&self, screen: P2) -> Vec<Rect> {
        if self.aar.is_some() {
            return Vec::new();
        }
        let n = self.roster().len() as f32;
        vec![self.info(screen).0, Rect::new(4.0, TOP_H + 4.0, ROSTER_W + 4.0, 24.0 + n * 24.0)]
            .into_iter()
            .chain(self.fire_panel(n))
            .chain(self.air_panel(n))
            .chain(self.code_panel(n))
            .chain([hud::minimap_frame(screen), hud::log_frame(screen), hud::card_frame(screen)])
            .collect()
    }

    /// Battery status lines, under the roster: (frame, lines).
    fn fire_lines(&self) -> Vec<(String, Rgba)> {
        use sim::view::BatteryStatus;
        let mut out = Vec::new();
        for b in &self.picture().fire_support {
            out.push((format!("{}  {}", b.callsign, b.name), style::TEXT));
            let status = match b.status {
                BatteryStatus::Ready => "READY".to_owned(),
                BatteryStatus::Mission { volleys_left, impact_in_s, kind, .. } => {
                    let eta = impact_in_s.map_or(String::new(), |s| format!(", IMPACT {:.0} S", s));
                    format!("MISSION {} {volleys_left} TO FIRE{eta}", fire_kind_name(kind))
                }
                BatteryStatus::Displacing { ready_in_s } => {
                    format!("DISPLACING, {:.0} MIN", (ready_in_s / 60.0).ceil())
                }
            };
            let mines = if b.mine_rounds > 0 { format!("  MINE {}", b.mine_rounds) } else { String::new() };
            out.push((format!("HE {}  SMK {}{mines}", b.he_rounds, b.smoke_rounds), style::TEXT_DIM));
            out.push((status, style::TEXT_DIM));
            if let Some(s) = b.restock_in_s {
                out.push((
                    format!("RESUPPLY IN {:.0} MIN, {} LEFT", (s / 60.0).ceil(), b.resupplies_left),
                    style::TEXT_DIM,
                ));
            }
        }
        out
    }

    fn fire_panel(&self, roster_rows: f32) -> Option<Rect> {
        let n = self.fire_lines().len() as f32;
        (n > 0.0).then(|| Rect::new(4.0, TOP_H + 8.0 + 24.0 + roster_rows * 24.0, ROSTER_W + 4.0, 26.0 + n * 16.0))
    }

    /// Top bar (game part), panels and the command card. Buttons are drawn by the caller.
    pub fn draw_ui(&self, f: &mut Frame, screen: P2) {
        let (state, sc) = self.state_text();
        f.text(&format::clock(self.sim.clock_s()), 10.0, 8.0, style::FONT_L - 4, style::TEXT);
        f.text(&state, 104.0, 10.0, style::FONT_S, sc);
        if let Some(a) = &self.aar {
            a.draw_ui(f, screen, &self.recorder, self.sim.side_names(), self.scenario.start_time_s as f64);
            return;
        }
        self.draw_hint(f, screen);
        self.draw_strip_text(f, screen);
        let side = &self.sim.side_names()[self.side.0 as usize];
        // After the top-bar buttons: the AI CMD slot has a fixed width (PT2 H2).
        let auto_w = hud::text_w("AI CMD ON", style::FONT_S) + 20.0;
        let matrix_w = hud::text_w("MATRIX", style::FONT_S) + 20.0;
        let title = format!("{side}  /  {}", self.scenario.name);
        let title_x = 470.0 + auto_w + matrix_w;
        f.text(&title, title_x, 10.0, style::FONT_S, style::TEXT_DIM);
        // The weather follows a long title (a quick battle's) instead of running into it.
        let wx_x = (title_x + f.text_width(&title, style::FONT_S) + 24.0).max(800.0);
        let w = &self.sim.perceived(self.side).weather;
        let sky = match w.sun_elevation_deg {
            e if e > 0.0 => "DAY",
            e if e > -6.0 => "CIVIL TWILIGHT",
            e if e > -12.0 => "NAUTICAL TWILIGHT",
            _ => "NIGHT",
        };
        let mut wx = format!("{sky}  {}  WX VIS {}", w.label, format::distance(w.visibility_m));
        if w.precipitation_mm_h > 0.0 {
            wx.push_str(&format!("  {:.0} MM/H", w.precipitation_mm_h));
        }
        if w.traction_factor < 0.9 {
            wx.push_str("  GOING SOFT");
        }
        // Between the left bar and the map-screen buttons on the right (about 500 px); shortened,
        // then left out, on narrow screens (small windows, large UI scale).
        let room = screen[0] - 500.0 - wx_x;
        let short = format!("WX VIS {}", format::distance(w.visibility_m));
        if f.text_width(&wx, style::FONT_S) <= room {
            f.text(&wx, wx_x, 10.0, style::FONT_S, style::TEXT_DIM);
        } else if f.text_width(&short, style::FONT_S) <= room {
            f.text(&short, wx_x, 10.0, style::FONT_S, style::TEXT_DIM);
        }

        let prompt = self.prompt();
        let mode = match self.order_mode {
            OrderMode::Now => String::new(),
            OrderMode::OnEnemyCrossing => format!(
                "NEXT ORDER ON ENEMY CROSSING {}",
                self.last_phase_line().map_or("(NO PHASE LINE)".into(), |g| g.label.clone())
            ),
            OrderMode::InFiveMinutes => "NEXT ORDER AT +5 MIN".into(),
        };
        let mut py = TOP_H + 6.0;
        // (The end-of-mission panel is the app's: it carries menu buttons.)
        for (t, c) in [(prompt, style::AMBER), (mode, style::SELECT)] {
            if t.is_empty() {
                continue;
            }
            let w = f.text_width(&t, style::FONT_S) + 24.0;
            let x = (screen[0] - w) / 2.0;
            hud::panel(f, Rect::new(x, py, w, 24.0));
            f.text(&t, x + 12.0, py + 6.0, style::FONT_S, c);
            py += 28.0;
        }

        // Roster.
        let n = self.roster().len() as f32;
        hud::panel(f, Rect::new(4.0, TOP_H + 4.0, ROSTER_W + 4.0, 24.0 + n * 24.0));
        f.text("ORDER OF BATTLE", 12.0, TOP_H + 10.0, style::FONT, style::TEXT_DIM);
        if let Some(r) = self.fire_panel(n) {
            hud::panel(f, r);
            f.text("FIRE SUPPORT", r.x + 8.0, r.y + 6.0, style::FONT, style::TEXT_DIM);
            for (k, (l, c)) in self.fire_lines().iter().enumerate() {
                f.text(l, r.x + 8.0, r.y + 24.0 + k as f32 * 16.0, style::FONT_S, *c);
            }
        }
        self.draw_air_panel(f, n);
        if let Some(r) = self.code_panel(n) {
            hud::panel(f, r);
            f.text("CODE WORDS", r.x + 8.0, r.y + 6.0, style::FONT, style::TEXT_DIM);
        }

        // Selection panel.
        let (r, head, _, foot) = self.info(screen);
        hud::panel(f, r);
        for (k, (l, c)) in head.iter().enumerate() {
            f.text(l, r.x + 10.0, r.y + 8.0 + k as f32 * 18.0, style::FONT_S, *c);
        }
        for (k, (l, c)) in foot.iter().enumerate() {
            let y = r.y + r.h - 6.0 - (foot.len() - k) as f32 * 18.0;
            f.text(l, r.x + 10.0, y + 3.0, style::FONT_S, *c);
        }

        // Radio log.
        self.radio_char_w.set(f.text_width("ETAOINSRHL", style::FONT_S) / 10.0);
        let lr = hud::log_frame(screen);
        hud::panel(f, lr);
        f.text("RADIO NET", lr.x + 8.0, lr.y + 5.0, style::FONT, style::TEXT_DIM);
        if self.radio_back > 0 {
            let back = format!("{} NEWER BELOW · WHEEL", self.radio_back);
            let w = f.text_width(&back, style::FONT);
            f.text(&back, lr.x + lr.w - w - 8.0, lr.y + 5.0, style::FONT, style::AMBER);
        }
        for (k, (l, _)) in self.radio_rows(screen).iter().enumerate() {
            f.text(l, lr.x + 8.0, lr.y + 20.0 + k as f32 * RADIO_ROW_H, style::FONT_S, style::TEXT);
        }
        // The typed order line (TODO G7), over the top of the radio log.
        if let Some(tf) = &self.typed {
            let (x, y, w, h) = (lr.x, lr.y - 50.0, lr.w, 46.0);
            f.rect(x, y, w, h, style::PANEL);
            f.rect_lines(x, y, w, h, style::AMBER);
            let caret: String = tf.text.chars().take(tf.caret).collect();
            f.text(&format!("ORDER> {}", tf.text.to_ascii_uppercase()), x + 8.0, y + 5.0, style::FONT, style::AMBER);
            let cx = x + 8.0 + f.text_width(&format!("ORDER> {}", caret.to_ascii_uppercase()), style::FONT);
            f.line([cx, y + 5.0], [cx, y + 21.0], 1.0, style::AMBER);
            let hint = format!("ENTER SENDS · ESC CANCELS · {}", typed::EXAMPLES);
            f.text(&hint, x + 8.0, y + 27.0, style::FONT_S, style::TEXT_DIM);
        }

        // Command card frame and title.
        let cr = hud::card_frame(screen);
        hud::panel(f, cr);
        let title = match (self.sel_platoon, self.sel_unit) {
            (Some(p), _) => {
                let mut t = format!("ORDERS: PLATOON {}", self.platoon_cs(p));
                for a in self.followers() {
                    t.push_str(&format!(" + {}", self.platoon_cs(a)));
                }
                t
            }
            (None, Some(u)) => format!("ORDERS: {}", self.picture().unit(u).map_or("?".into(), |u| u.callsign.clone())),
            _ => "ORDERS: NO SELECTION".into(),
        };
        f.text(&title, cr.x + 8.0, cr.y + 6.0, style::FONT, style::TEXT_DIM);
        if self.draft.is_empty()
            && !matches!(self.tool, Tool::BattlePosition { .. } | Tool::Graphic { kind: DrawKind::PhaseLine, .. })
        {
            let rows = [
                ("ORDERS", self.scope_lines(false)),
                ("POSTURE", self.scope_lines(true)),
                ("FIRES", ["SUPPORT".into(), "STAFF".into()]),
            ];
            for (k, (label, [head, tail])) in rows.iter().enumerate() {
                let r = hud::card_cell(screen, k * hud::CARD_COLS);
                f.text(label, cr.x + 8.0, r.y + 4.0, style::FONT, style::TEXT);
                f.text(head, cr.x + 8.0, r.y + 18.0, style::FONT, style::TEXT_DIM);
                f.text(tail, cr.x + 8.0, r.y + 30.0, style::FONT, style::TEXT_DIM);
            }
        }
        if self.matrix_shown {
            self.draw_matrix(f, screen);
        }
    }

    /// Own units, contacts and routes on the minimap.
    pub fn draw_minimap(&self, f: &mut Frame, m: &Minimap) {
        if self.aar.is_some() {
            return;
        }
        let pic = self.picture();
        for o in &self.scenario.objectives {
            f.circle_lines(m.to_px(o.centre), (o.radius_m / m.w_m) as f32 * m.r.w, style::AMBER);
        }
        for g in &pic.graphics {
            if let SimGraphic::PhaseLine { points } = &g.kind {
                for w in points.windows(2) {
                    f.line(m.to_px(w[0]), m.to_px(w[1]), 1.0, style::TEXT_DIM);
                }
            }
        }
        for pv in &pic.platoons {
            for w in pv.route.windows(2) {
                f.line(m.to_px(w[0]), m.to_px(w[1]), 1.0, style::ROUTE);
            }
        }
        for c in pic.live_contacts() {
            let p = m.to_px(c.pos);
            f.rect(p[0] - 2.0, p[1] - 2.0, 4.0, 4.0, style::HOSTILE);
        }
        for u in &pic.own {
            let p = m.to_px(u.pos);
            let c = if u.condition == Condition::Destroyed { style::TEXT_OFF } else { style::FRIENDLY };
            let sel = self.sel_unit == Some(u.id) || (u.platoon.is_some() && u.platoon == self.sel_platoon);
            f.circle(p, if sel { 3.0 } else { 2.0 }, if sel { style::SELECT } else { c });
        }
    }
}

const ROSTER_W: f32 = 236.0;
const OFF_MAP: &str = "UNABLE: GRID IS OFF THE MAP.";
/// A follower platoon's kept offset stops this far inside the map edge (m).
const FOLLOWER_EDGE_M: f64 = 100.0;
/// Radio log row height (px).
const RADIO_ROW_H: f32 = 16.0;
/// AUTO-PAUSE: a contact or fire event stops the clock only after this long without one (s).
const AUTO_PAUSE_QUIET_S: f64 = 60.0;

/// The y for a map label at (x, y) clear of those already placed: at most a few rows down, so a
/// big stack stays near its symbols rather than walking off down the map.
/// A fire mission's kind in radio and status text.
pub(crate) fn fire_kind_name(k: FireKind) -> &'static str {
    match k {
        FireKind::He => "HE",
        FireKind::Smoke => "SMOKE",
        FireKind::Mines => "SCATTERABLE MINES",
    }
}

/// A fire mission's kind on map labels and plan rows.
pub(crate) fn fire_kind_short(k: FireKind) -> &'static str {
    match k {
        FireKind::He => "HE",
        FireKind::Smoke => "SMK",
        FireKind::Mines => "MINES",
    }
}

/// Fire-for-effect volleys a call for fire asks for: HE three, smoke one, a scatterable minefield
/// four (FM 20-32 (1998) ch. 7: a planned minefield of a battery's rounds, laid in one mission).
pub(crate) fn fire_volleys(k: FireKind) -> u32 {
    match k {
        FireKind::He => 3,
        FireKind::Smoke => 1,
        FireKind::Mines => 4,
    }
}

fn free_label_y(taken: &mut Vec<P2>, x: f32, y: f32) -> f32 {
    const ROW: f32 = 11.0;
    let clash = |y: f32| taken.iter().any(|t| (t[0] - x).abs() < 60.0 && (t[1] - y).abs() < ROW);
    let y = (0..5).map(|k| y + k as f32 * ROW).find(|&y| !clash(y)).unwrap_or(y);
    taken.push([x, y]);
    y
}

/// Wrap a transmission at word boundaries; continuation rows are indented under the text.
fn wrap_radio(full: &str, max_chars: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut cur = String::new();
    for w in full.split(' ') {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > max_chars {
            rows.push(std::mem::take(&mut cur));
            cur.push_str("          ");
        }
        if !cur.is_empty() && !cur.ends_with(' ') {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    rows.push(cur);
    rows
}

/// Polyline in world coordinates; dashed for orders not yet acknowledged / drafts.
fn route_line(f: &mut Frame, cam: &Camera, pts: &[[f64; 2]], c: Rgba, dashed: bool) {
    for w in pts.windows(2) {
        let (a, b) = (cam.to_screen(w[0]), cam.to_screen(w[1]));
        if !dashed {
            f.line(a, b, 1.5, c);
            continue;
        }
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let n = (len / 8.0).ceil().max(1.0) as usize;
        for k in (0..n).step_by(2) {
            let t0 = k as f32 / n as f32;
            let t1 = ((k + 1) as f32 / n as f32).min(1.0);
            let p = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            f.line(p(t0), p(t1), 1.5, c);
        }
    }
}

/// Checkpoints (numbered) and the destination of a route.
fn checkpoints(f: &mut Frame, cam: &Camera, pts: &[[f64; 2]], c: Rgba) {
    let Some((last, cps)) = pts.split_last() else { return };
    for (i, p) in cps.iter().enumerate() {
        // Dark disc behind the number so it reads over any map layer.
        let s = cam.to_screen(*p);
        f.circle(s, 10.0, style::PANEL);
        f.circle_lines(s, 10.0, c);
        let t = format!("{}", i + 1);
        let tw = f.text_width(&t, style::FONT_S);
        f.text(&t, s[0] - tw / 2.0, s[1] - style::FONT_S as f32 / 2.0, style::FONT_S, c);
        let cw = f.text_width("CP", style::FONT_S);
        f.rect(s[0] + 11.0, s[1] - 8.0, cw + 6.0, 16.0, style::PANEL);
        f.text("CP", s[0] + 14.0, s[1] - style::FONT_S as f32 / 2.0, style::FONT_S, c);
    }
    let s = cam.to_screen(*last);
    f.line([s[0] - 6.0, s[1] - 6.0], [s[0] + 6.0, s[1] + 6.0], 1.5, c);
    f.line([s[0] - 6.0, s[1] + 6.0], [s[0] + 6.0, s[1] - 6.0], 1.5, c);
}

/// Vehicle or squad type of an own unit.
fn type_name(u: &OwnUnit) -> String {
    u.squad.as_ref().map_or_else(|| u.vehicle_name.clone(), |s| s.type_name.clone())
}

impl Game {
    /// A march speed as shown; MAX under limited visibility names the doctrine's default speed
    /// the platoon then goes at (TODO G6).
    fn speed_shown(&self, v: Option<f64>) -> String {
        let w = &self.picture().weather;
        let d = self.sim.doctrine(self.side);
        let lv = d.map_or(f64::INFINITY, |d| sim::platoon_ai::limited_visibility_speed(d, w));
        let dark = d.and_then(|d| d.limited_visibility.as_ref()).is_some_and(|l| w.light < l.light_below.get());
        match v {
            None if lv.is_finite() => format!("MAX ({} {})", if dark { "NIGHT" } else { "FOG" }, format::kmh(lv)),
            v => speed_short(v),
        }
    }
}

fn speed_short(v: Option<f64>) -> String {
    v.map_or("MAX".into(), |v| format!("{} KM/H", format::kmh(v)))
}

/// Radio suffix for an ordered march speed.
fn speed_radio(v: Option<f64>) -> String {
    v.map_or(String::new(), |v| format!(", SPEED {}", format::kmh(v)))
}

fn short_task(u: &sim::view::OwnUnit) -> String {
    let t = match &u.task {
        Task::Idle if u.held => "HALTED, ROUTE HELD".to_owned(),
        Task::Idle => "HALTED".to_owned(),
        Task::Moving { remaining_m } => format!("MOVING {}", format::distance(*remaining_m)),
        Task::Set => u.position_note.clone().unwrap_or("SET".into()),
        Task::Engaging => "ENGAGING".into(),
        Task::Overwatch => "OVERWATCH".into(),
        Task::Occupying => "OCCUPYING".into(),
    };
    let t = match (u.service, &u.task) {
        (_, Task::Engaging) | (None, _) => t,
        (Some(ServiceStage::ToPoint), _) => "RESUPPLY: TO POINT".into(),
        (Some(ServiceStage::Waiting), _) => "RESUPPLY: WAITING".into(),
        (Some(ServiceStage::Served), _) => "RESUPPLY: SERVED".into(),
        (Some(ServiceStage::Done), _) => "RESUPPLIED".into(),
    };
    match u.condition {
        _ if u.recovery.is_some() => recovery_text(u.recovery).unwrap_or_default(),
        Condition::Operational => t,
        Condition::MobilityKill => "M-KILL".into(),
        Condition::FirepowerKill => "F-KILL".into(),
        Condition::Destroyed => "DESTROYED".into(),
    }
}

/// A recovery stage as card text (M8c).
fn recovery_text(s: Option<sim::view::RecoveryStage>) -> Option<String> {
    use sim::view::RecoveryStage as S;
    Some(match s? {
        S::Awaiting => "AWAITING RECOVERY".into(),
        S::UnderTow => "UNDER TOW".into(),
        S::InRepair { ready_in_s } => format!("IN REPAIR, {} MIN", (ready_in_s / 60.0).ceil() as u32),
        S::ToVehicle => "TO VEHICLE".into(),
        S::HookingUp => "HOOKING UP".into(),
        S::Towing => "TOWING".into(),
        S::Unhooking => "UNHOOKING".into(),
        S::Returning => "TO UMCP".into(),
    })
}

/// What a supply point has left: "UNLIMITED" or "1200 L · APFSDS 120-A 40 · SMOKE SALVOS 4".
pub fn stock_text(sp: &sim::view::SupplyPointView) -> String {
    if sp.unlimited {
        return "UNLIMITED".into();
    }
    let mut parts = vec![format!("{:.0} L", sp.fuel_l)];
    parts.extend(sp.rounds.iter().map(|(l, n)| format!("{} {n}", l.to_uppercase())));
    if sp.smoke_salvos > 0 {
        parts.push(format!("SMOKE SALVOS {}", sp.smoke_salvos));
    }
    parts.join(" · ")
}

fn short_technique(t: Technique) -> &'static str {
    match t {
        Technique::Traveling => "TRAVEL",
        Technique::TravelingOverwatch => "TRAV OVW",
        Technique::BoundingOverwatch => "BOUND OVW",
    }
}

fn weapons_str(w: WeaponsStatus) -> &'static str {
    match w {
        WeaponsStatus::Free => "FREE",
        WeaponsStatus::Tight => "TIGHT",
        WeaponsStatus::Hold => "HOLD",
    }
}

fn condition_colour(c: Condition) -> Rgba {
    match c {
        Condition::Operational => style::TEXT,
        Condition::Destroyed => style::HOSTILE,
        _ => style::AMBER,
    }
}

pub fn format_formation(f: Formation) -> String {
    let mut s = String::new();
    for (i, c) in format!("{f:?}").chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            s.push(' ');
        }
        s.push(c.to_ascii_uppercase());
    }
    s
}

pub fn format_technique(t: Technique) -> &'static str {
    match t {
        Technique::Traveling => "TRAVELING",
        Technique::TravelingOverwatch => "TRAVELING OVERWATCH",
        Technique::BoundingOverwatch => "BOUNDING OVERWATCH",
    }
}

fn kill_text(k: KillKind) -> &'static str {
    match k {
        KillKind::Catastrophic => "DESTROYED",
        KillKind::Firepower => "FIREPOWER KILL",
        KillKind::Mobility => "MOBILITY KILL",
        KillKind::Crew => "CREW CASUALTIES",
    }
}

/// Terse radio text for an event (callsign, grid, distance; no flavour).
pub fn radio_text(e: &Event, pic: &PerceivedWorld, game: &Game) -> Option<String> {
    let unit = |id: EntityId| pic.unit(id);
    Some(match e {
        Event::RoutePlanned { unit: u, length_m } => {
            let u = unit(*u)?;
            let dest = u.route.last().map_or(format::grid(u.pos), |&p| format::grid(p));
            format!("{}: MOVING TO GRID {dest}, {}.", u.callsign, format::distance(*length_m))
        }
        Event::NoRoute { unit: u } => format!("{}: UNABLE. NO ROUTE.", unit(*u)?.callsign),
        Event::Arrived { unit: u } => {
            let u = unit(*u)?;
            format!("{}: SET AT GRID {}.", u.callsign, format::grid(u.pos))
        }
        Event::Halted { unit: u } => {
            let u = unit(*u)?;
            if u.platoon.is_some() {
                return None;
            }
            format!("{}: HALTED AT GRID {}.", u.callsign, format::grid(u.pos))
        }
        Event::SmokeLaunched { unit: u, auto } => {
            let u = unit(*u)?;
            format!("{}: {}SMOKE LAUNCHED.", u.callsign, if *auto { "CONTACT, " } else { "" })
        }
        Event::Stuck { unit: u } => {
            let u = unit(*u)?;
            format!("{}: IMMOBILE AT GRID {}.", u.callsign, format::grid(u.pos))
        }
        Event::MineStrike { unit: u, kit, kill } => {
            let u = unit(*u)?;
            match (kit, kill) {
                (true, _) => format!("{}: MINE DETONATED ON THE KIT.", u.callsign),
                (false, Some(sim::KillKind::Catastrophic)) => format!("{}: MINE STRIKE. DESTROYED.", u.callsign),
                (false, Some(_)) => {
                    format!("{}: MINE STRIKE. IMMOBILISED AT GRID {}.", u.callsign, format::grid(u.pos))
                }
                (false, None) => format!("{}: MINE STRIKE. NO DAMAGE.", u.callsign),
            }
        }
        Event::BatteryLocated { side, at } if *side == pic.side => {
            format!("RADAR: HOSTILE BATTERY LOCATED, GRID {}.", format::grid(*at))
        }
        Event::WeatherChanged { label, visibility_m } => {
            format!("WEATHER: {}, VISIBILITY {}.", label.to_uppercase(), format::distance(*visibility_m))
        }
        Event::BridgeBlown { side, at } if *side == pic.side => format!("BRIDGE AT GRID {} BLOWN.", format::grid(*at)),
        Event::ObstacleSeen { side, obstacle } if *side == pic.side => {
            let o = pic.obstacles.iter().find(|o| o.id == *obstacle)?;
            let mid = o.points[o.points.len() / 2];
            format!("OBSTACLE SPOTTED: {}, GRID {}.", o.name, format::grid(mid))
        }
        Event::OutOfFuel { unit: u } => {
            let u = unit(*u)?;
            format!("{}: BLACK ON FUEL AT GRID {}.", u.callsign, format::grid(u.pos))
        }
        Event::OrderReceived { side, to } if *side == pic.side => match to {
            Addressee::Platoon(p) => format!("{}: ROGER, OUT.", game.platoon_cs(*p)),
            Addressee::Unit(u) => format!("{}: ROGER.", unit(*u)?.callsign),
        },
        Event::SpotReport { side, reporter, contact, level, new, range_m } if *side == pic.side => {
            let c = pic.contact(*contact)?;
            let r = unit(*reporter)?;
            let infantry = c.kind == Some(sim::view::ContactKind::Infantry);
            let what = match (&c.type_name, level) {
                (Some(t), _) => t.clone(),
                (None, ContactLevel::Recognised) if infantry => "DISMOUNTED INFANTRY".into(),
                (None, ContactLevel::Recognised) => "TANK".into(),
                (None, _) => "UNKNOWN".into(),
            };
            let dir = format::mils(ai::drive::bearing(r.pos, c.pos));
            let head = if *new { "CONTACT" } else { "UPDATE" };
            let rel = refs::relative_to_picture(pic, c.pos).map_or(String::new(), |t| format!(" {t}."));
            format!(
                "{}: {head}, {what}, GRID {}, DIRECTION {dir}, {}.{rel}",
                r.callsign,
                format::grid(c.pos),
                format::distance(*range_m)
            )
        }
        Event::ShotResult { unit: u, kill: Some(k), .. } => {
            let u = unit(*u)?;
            match k {
                KillKind::Catastrophic => format!("{}: TARGET DESTROYED.", u.callsign),
                _ => format!("{}: TARGET HIT.", u.callsign),
            }
        }
        Event::Hit { unit: u, penetrated, kill } => {
            let u = unit(*u)?;
            match (kill, penetrated) {
                (Some(KillKind::Catastrophic), _) => {
                    format!("{} IS DESTROYED AT GRID {}.", u.callsign, format::grid(u.pos))
                }
                (Some(k), _) => format!("{}: HIT. {}.", u.callsign, kill_text(*k)),
                (None, false) => format!("{}: HIT, NO PENETRATION.", u.callsign),
                (None, true) => format!("{}: HIT, MINOR DAMAGE.", u.callsign),
            }
        }
        Event::Casualties { unit: u, lost, left, .. } => {
            let u = unit(*u)?;
            match left {
                0 => format!("{}: SQUAD DESTROYED AT GRID {}.", u.callsign, format::grid(u.pos)),
                _ => {
                    let men = if *lost == 1 { "CASUALTY" } else { "CASUALTIES" };
                    format!("{}: {lost} {men}, {left} FIT TO FIGHT.", u.callsign)
                }
            }
        }
        Event::TriggerFired { side, id } if *side == pic.side => {
            let t = pic.triggers.iter().find(|t| t.id == *id)?;
            format!("CONTINGENCY {}: EXECUTE {}.", id, t.order)
        }
        Event::CodeWordSent { side, word } if *side == pic.side => {
            format!("ALL STATIONS, CODE WORD {}.", game.code_word_name(*word))
        }
        Event::PlatoonReport { side, platoon, report } if *side == pic.side => {
            let cs = game.platoon_cs(*platoon);
            match report {
                PlatoonReport::Jamming { bearing } => format!("{cs}: JAMMING, DIRECTION {}.", format::mils(*bearing)),
                PlatoonReport::SayAgain => format!("{cs}: SAY AGAIN, OVER."),
                PlatoonReport::Wilco { word } => format!("{cs}: {}, WILCO.", game.code_word_name(*word)),
                PlatoonReport::SetAt { pos } => format!("{cs}: SET AT GRID {}.", format::grid(*pos)),
                PlatoonReport::NoRoute => format!("{cs}: UNABLE. NO ROUTE."),
                PlatoonReport::AtSupplyPoint { point } => {
                    let sp = pic.supply_points.iter().find(|s| s.id == *point).map(|s| s.callsign.clone());
                    format!("{cs}: AT {}, TAKING ON SUPPLIES.", sp.unwrap_or_else(|| "SUPPLY POINT".into()))
                }
                PlatoonReport::Resupplied { complete: true } => format!("{cs}: RESUPPLY COMPLETE."),
                PlatoonReport::LogpacReceived { refuel: true } => format!("{cs}: LOGPAC RECEIVED. REFUELLED."),
                PlatoonReport::LogpacReceived { refuel: false } => format!("{cs}: LOGPAC RECEIVED. REARMED."),
                PlatoonReport::Resupplied { complete: false } => format!("{cs}: RESUPPLY PARTIAL. SUPPLIES SHORT."),
                PlatoonReport::TrucksReturning { fuel_l, rounds } => {
                    format!("{cs}: RESUPPLY DONE, RETURNING. {rounds} RDS, {:.0} L LEFT.", fuel_l)
                }
                PlatoonReport::TrucksWithdrawing => format!("{cs}: UNDER FIRE, WITHDRAWING."),
                PlatoonReport::RecoveryMoving { vehicle } => format!("{cs}: MOVING TO {vehicle}."),
                PlatoonReport::RecoveryTowing { vehicle } => format!("{cs}: {vehicle} HOOKED UP, TOWING TO UMCP."),
                PlatoonReport::RecoveryComplete { recovered: 0 } => format!("{cs}: RECOVERY COMPLETE. NONE RECOVERED."),
                PlatoonReport::RecoveryComplete { recovered } => {
                    format!("{cs}: RECOVERY COMPLETE, {recovered} AT UMCP.")
                }
                PlatoonReport::Repaired { vehicle } => format!("{vehicle}: REPAIRED AT UMCP, OPERATIONAL."),
                PlatoonReport::BeyondRepair { vehicle } => format!("{cs}: {vehicle} BEYOND REPAIR, EVACUATING."),
                PlatoonReport::SetInPosition { hull_down, turret_down, exposed, masked, partial, facing } => {
                    // Only the groups present, hull-down always (M11); a warning when most of
                    // the platoon cannot see the threat.
                    let mut parts = vec![format!("{hull_down} HULL-DOWN")];
                    for (n, what) in [
                        (*turret_down, "TURRET-DOWN"),
                        (*partial, "PARTIAL VIEW"),
                        (*exposed, "EXPOSED"),
                        (*masked, "MASKED"),
                    ] {
                        if n > 0 {
                            parts.push(format!("{n} {what}"));
                        }
                    }
                    let total = hull_down + turret_down + partial + exposed + masked;
                    let warn = if 2 * *masked > total { " MOST TANKS MASKED: NO FIELD OF FIRE." } else { "" };
                    format!("{cs}: SET IN BP. {}. ORIENTED {} MILS.{warn}", parts.join(", "), format::mils(*facing))
                }
                PlatoonReport::Contact { at, toward } => format!(
                    "{cs}: CONTACT, DIRECTION {}, {}.{} ACTION, ENGAGING.",
                    format::mils(ai::drive::bearing(*at, *toward)),
                    format::distance(((toward[0] - at[0]).powi(2) + (toward[1] - at[1]).powi(2)).sqrt()),
                    refs::relative_to_picture(pic, *toward).map_or(String::new(), |t| format!(" {t}."))
                ),
                PlatoonReport::AirAttack { helicopters, bearing, reaction } => format!(
                    "{cs}: AIR ATTACK, {}, DIRECTION {}.{}",
                    if *helicopters { "HELICOPTERS" } else { "FIXED WING" },
                    format::mils(*bearing),
                    match reaction {
                        ai::picture::AirReaction::Disperse => " DISPERSING.",
                        ai::picture::AirReaction::Continue => " CONTINUING.",
                    }
                ),
                PlatoonReport::Ambush { at, from, reaction } => format!(
                    "{cs}: CONTACT, AMBUSH, ANTI-TANK FIRE FROM GRID {}, DIRECTION {}.{}",
                    format::grid(*from),
                    format::mils(ai::drive::bearing(*at, *from)),
                    match reaction {
                        ai::picture::AmbushReaction::ReverseOut => " BACKING OUT, SMOKE.",
                        ai::picture::AmbushReaction::DriveThrough => " DRIVING THROUGH, SMOKE.",
                        ai::picture::AmbushReaction::Halt => " ENGAGING.",
                    }
                ),
                PlatoonReport::Obstacle { kind, at, reaction } => format!(
                    "{cs}: OBSTACLE, {kind}, GRID {}. {}",
                    format::grid(*at),
                    match reaction {
                        ai::picture::ObstacleReaction::Bypass => "BYPASSING.",
                        ai::picture::ObstacleReaction::Breach => "BREACHING.",
                        ai::picture::ObstacleReaction::Halt => "HOLDING SHORT.",
                    }
                ),
                PlatoonReport::NoBypass => format!("{cs}: NO BYPASS. HOLDING SHORT OF OBSTACLE."),
                PlatoonReport::NoBreachAsset => format!("{cs}: NO BREACHING ASSET. HOLDING SHORT OF OBSTACLE."),
                PlatoonReport::Breaching { at } => format!("{cs}: BREACHING AT GRID {}.", format::grid(*at)),
                PlatoonReport::LaneOpen { at } => {
                    format!("{cs}: LANE OPEN AT GRID {}. MOVING THROUGH.", format::grid(*at))
                }
                PlatoonReport::BreachFailed => format!("{cs}: BREACH FAILED. HOLDING."),
                PlatoonReport::ObstacleBuilt { kind, at } => {
                    format!("{cs}: {kind} COMPLETE, GRID {}.", format::grid(*at))
                }
                PlatoonReport::BuildStopped => format!("{cs}: OBSTACLE WORK STOPPED. NO ENGINEERS FIT TO WORK."),
                PlatoonReport::BridgeRetrieved { at } => {
                    format!("{cs}: BRIDGE RECOVERED AT GRID {}. READY TO LAUNCH.", format::grid(*at))
                }
                PlatoonReport::RetrieveStopped => format!("{cs}: BRIDGE RECOVERY STOPPED. LAUNCHER DOWN."),
                PlatoonReport::Bypass { enemy, via } => {
                    format!("{cs}: ENEMY AT GRID {}. BYPASS VIA GRID {}.", format::grid(*enemy), format::grid(*via))
                }
                PlatoonReport::BreakingContact { threat: Some(threat) } => {
                    format!("{cs}: BREAKING CONTACT, THREAT GRID {}. SMOKE, WITHDRAWING.", format::grid(*threat))
                }
                PlatoonReport::BreakingContact { threat: None } => {
                    format!("{cs}: BREAKING CONTACT, NO THREAT SEEN. WITHDRAWING.")
                }
                PlatoonReport::ContinuingMission => format!("{cs}: CONTACT LOST. CONTINUING MISSION."),
                PlatoonReport::IndirectFire { at, clearing } => format!(
                    "{cs}: INDIRECT FIRE, GRID {}.{} {}.",
                    format::grid(*at),
                    refs::relative_to_picture(pic, *at).map_or(String::new(), |t| format!(" {t}.")),
                    if *clearing { "CLEARING IMPACT AREA" } else { "BUTTONED UP, HOLDING" }
                ),
                PlatoonReport::AtCheckpoint { n, waiting: true } => {
                    let step = pic.platoon(*platoon).and_then(|v| v.plan.as_ref()?.plan.steps.get(*n as usize - 1));
                    match step.and_then(|s| s.wait.as_ref()) {
                        Some(w) => format!("{cs}: CP {n}. WAITING {}.", game.condition_set_text(w)),
                        None => format!("{cs}: CP {n}. WAITING."),
                    }
                }
                PlatoonReport::AtCheckpoint { n, waiting: false } => format!("{cs}: AT CP {n}."),
                PlatoonReport::PlanBranch { to } => {
                    // The branch that led here: its first condition says why.
                    let why = pic
                        .platoon(*platoon)
                        .and_then(|v| v.plan.as_ref())
                        .and_then(|pv| {
                            let id = pv.plan.steps.get(*to as usize - 1)?.id;
                            pv.plan.steps.iter().find_map(|s| s.branch.as_ref().filter(|b| b.goto == id))
                        })
                        .and_then(|b| b.when.conditions.first())
                        .map_or("CONTACT", |c| match c {
                            TriggerCondition::UnderFire { .. } => "UNDER FIRE",
                            TriggerCondition::Ambushed { .. } => "AMBUSHED",
                            TriggerCondition::StrengthAtMost { .. } => "LOSSES",
                            TriggerCondition::EnemyCrosses { .. } | TriggerCondition::EnemyInArea { .. } => "ENEMY",
                            _ => "CONTACT",
                        });
                    format!("{cs}: {why}, MOVING TO CP {to}.")
                }
                PlatoonReport::PlanComplete => format!("{cs}: PLAN COMPLETE."),
                PlatoonReport::Bounding { section } => format!("{cs}: SECTION {section} BOUNDING."),
                PlatoonReport::Dismounted => format!("{cs}: DISMOUNTED."),
                PlatoonReport::Mounted => format!("{cs}: MOUNTED."),
                PlatoonReport::Strength { remaining, of } => {
                    let squads = pic
                        .platoon(*platoon)
                        .is_some_and(|pv| pv.members.iter().filter_map(|m| pic.unit(*m)).any(|u| u.squad.is_some()));
                    let what = if squads { "SQUADS" } else { "VEHICLES" };
                    format!("{cs}: {remaining} OF {of} {what} OPERATIONAL.")
                }
            }
        }
        Event::ApsIntercept { unit, screen } if pic.unit(*unit).is_some() => {
            let cs = pic.unit(*unit).map_or("?".to_owned(), |u| u.callsign.clone());
            if *screen {
                format!("{cs}: ROOF SCREEN SET OFF A TOP-ATTACK WARHEAD.")
            } else {
                format!("{cs}: APS ENGAGED, ROUND DEFEATED.")
            }
        }
        Event::Fratricide { side, shooter, victim } if *side == pic.side => {
            let cs = |id: &sim::EntityId| pic.unit(*id).map_or("?".to_owned(), |u| u.callsign.clone());
            format!("CHECK FIRE, CHECK FIRE. {} HIT BY FRIENDLY FIRE FROM {}.", cs(victim), cs(shooter))
        }
        Event::FiresFratricide { side, battery, victim, kill, men } if *side == pic.side => {
            // Own artillery on own units (E10): the cease-fire call, in brevity terms.
            let cs = pic.fire_support.iter().find(|b| b.id == *battery).map_or("ARTY", |b| b.callsign.as_str());
            let who = pic.unit(*victim).map_or("?".to_owned(), |u| u.callsign.clone());
            let what = match (kill, men) {
                (Some(_), _) => "VEHICLE DAMAGED",
                (None, m) if *m > 0 => "CASUALTIES",
                _ => "NEAR MISS",
            };
            format!("CHECK FIRE, CHECK FIRE. {who} HIT BY FRIENDLY ARTILLERY ({cs}), {what}.")
        }
        Event::FireSupport { side, battery, at, report } if *side == pic.side => {
            let cs = pic.fire_support.iter().find(|b| b.id == *battery).map_or("ARTY", |b| b.callsign.as_str());
            match report {
                FireReport::Accepted { eta_s } => format!(
                    "{cs}: FIRE MISSION, GRID {}. SHOT IN {:.0} SECONDS, OVER.",
                    format::grid(*at),
                    (eta_s / 5.0).round() * 5.0
                ),
                FireReport::Denied(why) => format!(
                    "{cs}: UNABLE. {}.",
                    match why {
                        DenyReason::OutOfRange => "OUT OF RANGE",
                        DenyReason::TooClose => "BELOW MINIMUM RANGE",
                        DenyReason::NoAmmo => "NO AMMUNITION",
                        DenyReason::Busy => "MISSION IN PROGRESS",
                        DenyReason::NoMission => "NO MISSION TO ADJUST",
                        DenyReason::Displacing => "DISPLACING",
                        DenyReason::OutOfAction => "OUT OF ACTION",
                    }
                ),
                FireReport::Shot => format!("{cs}: SHOT, OVER."),
                FireReport::Splash => format!("{cs}: SPLASH, OVER."),
                FireReport::RoundsComplete => format!("{cs}: ROUNDS COMPLETE, END OF MISSION."),
                FireReport::Ceased => format!("{cs}: CEASE FIRE, END OF MISSION."),
                FireReport::Resupplied { he, smoke } => format!("{cs}: RESUPPLIED. {he} HE, {smoke} SMOKE."),
                FireReport::Restocking { ready_in_s } => {
                    format!("{cs}: AMMUNITION LOW. RESUPPLY IN {:.0} MINUTES.", (ready_in_s / 60.0).ceil())
                }
                FireReport::Displacing { ready_in_s } => {
                    format!("{cs}: DISPLACING. READY IN {:.0} MINUTES.", (ready_in_s / 60.0).ceil())
                }
                FireReport::InPosition => format!("{cs}: IN POSITION, READY TO FIRE."),
                FireReport::GunLost { left: 0 } => format!("{cs}: UNDER COUNTER-BATTERY FIRE. OUT OF ACTION."),
                FireReport::GunLost { left } => {
                    format!("{cs}: UNDER COUNTER-BATTERY FIRE. ONE GUN LOST, {left} IN ACTION.")
                }
                FireReport::CheckFireAir => format!("{cs}: CHECK FIRE, AIRCRAFT ON THE GUN-TARGET LINE. HOLDING."),
            }
        }
        Event::Air { side, asset, report } if *side == pic.side => {
            let cs = pic.air.iter().find(|a| a.id == *asset).map_or("AIR", |a| a.callsign.as_str());
            air_text(cs, report)
        }
        Event::ScenarioEnd { winner, reason } => {
            let names = game.sim.side_names();
            let name = |s: SideId| names.get(s.0 as usize).cloned().unwrap_or_default();
            let why = match reason {
                EndReason::ForceDestroyed { side } => format!("{} COMBAT INEFFECTIVE", name(*side)),
                EndReason::ObjectiveSeized { side } => format!("OBJECTIVE SEIZED BY {}", name(*side)),
                EndReason::TimeLimit { holder: Some(h) } => format!("TIME. OBJECTIVE HELD BY {}", name(*h)),
                EndReason::TimeLimit { holder: None } => "TIME. OBJECTIVE CONTESTED".to_owned(),
            };
            format!("ENDEX. {why}. {} WINS.", winner.map_or("NO SIDE".into(), name))
        }
        _ => return None,
    })
}

/// Air net traffic in brevity terms (ATP 1-02.1; plan AIR-SUPPORT §9).
fn air_text(cs: &str, report: &sim::AirReport) -> String {
    use sim::AirReport as R;
    match report {
        R::Accepted { eta_s } => format!("{cs}: COPY. ON STATION IN {:.0} MINUTES.", (eta_s / 60.0).ceil()),
        R::Denied(why) => format!(
            "{cs}: UNABLE. {}.",
            match why {
                sim::AirDeny::NotAvailable => "NOT AVAILABLE",
                sim::AirDeny::Spent => "NO SORTIES",
                sim::AirDeny::Rearming => "REARMING",
                sim::AirDeny::DangerClose => "DANGER CLOSE, NOT ACCEPTED",
                sim::AirDeny::WrongTask => "WRONG TASK FOR THE ASSET",
                sim::AirDeny::NoLaser => "NO LASER DESIGNATOR",
            }
        ),
        R::OnStation => format!("{cs}: ON STATION, IN POSITION."),
        R::In { callsign, heading } => format!("{callsign}: IN, HEADING {}.", format::mils(*heading)),
        R::Tally { callsign } => format!("{callsign}: TALLY."),
        R::NoTally { callsign } => format!("{callsign}: NO TALLY, RE-ATTACKING."),
        R::AbortFriendlies { callsign } => format!("{callsign}: ABORTING, FRIENDLIES."),
        R::Aborted => format!("{cs}: ABORT, ABORT, ABORT. COPY."),
        R::Off { callsign, passes_left } => {
            format!("{callsign}: OFF, {passes_left} {} REMAINING.", if *passes_left == 1 { "PASS" } else { "PASSES" })
        }
        R::Winchester => format!("{cs}: WINCHESTER, RETURNING."),
        R::Bingo => format!("{cs}: BINGO, RETURNING."),
        R::Returning => format!("{cs}: RETURNING."),
        R::Rearming { ready_in_s } => format!("{cs}: REARMING. ON CALL IN {:.0} MINUTES.", (ready_in_s / 60.0).ceil()),
        R::OnCall => format!("{cs}: ON CALL."),
        R::Hit { callsign } => format!("{callsign}: HIT, RETURNING."),
        R::ShotDown { callsign } => format!("{cs}: {callsign} SHOT DOWN."),
        R::CheckFire { .. } => format!("{cs}: CHECK FIRE."),
    }
}

/// The platoon of a condition: `a` becomes `b` and `b` becomes `a`.
fn swap_platoon(c: &mut TriggerCondition, a: PlatoonId, b: PlatoonId) {
    let p = match c {
        TriggerCondition::FriendlyCrosses { platoon, .. }
        | TriggerCondition::ContactWithin { platoon, .. }
        | TriggerCondition::StrengthAtMost { platoon, .. }
        | TriggerCondition::UnderFire { platoon }
        | TriggerCondition::Ambushed { platoon }
        | TriggerCondition::ObstacleMet { platoon }
        | TriggerCondition::PlatoonAt { platoon, .. }
        | TriggerCondition::Jammed { platoon }
        | TriggerCondition::AirAttack { platoon } => platoon,
        TriggerCondition::EnemyCrosses { .. }
        | TriggerCondition::AtTime { .. }
        | TriggerCondition::Elapsed { .. }
        | TriggerCondition::CodeWord { .. }
        | TriggerCondition::EnemyInArea { .. } => return,
    };
    if *p == a {
        *p = b;
    } else if *p == b {
        *p = a;
    }
}

/// A platoon's task and destination, as the player's picture shows them (TODO PT2 H2).
#[derive(Debug, Clone, PartialEq)]
struct PlatoonTask {
    id: PlatoonId,
    callsign: String,
    task: String,
    dest: Option<[f64; 2]>,
}

fn platoon_tasks(p: &PerceivedWorld) -> Vec<PlatoonTask> {
    p.platoons
        .iter()
        .map(|v| PlatoonTask {
            id: v.id,
            callsign: v.callsign.clone(),
            task: v.task.clone(),
            dest: v.waypoints.last().copied(),
        })
        .collect()
}

/// Radio lines for the platoons whose orders the commander AI changed while it had the side:
/// one per platoon (`2: NOW SET IN BATTLE POSITION, GRID 123 456`), at most four, then `+N MORE`.
/// A new destination more than 100 m from the old one, or a new kind of task, counts.
fn ai_changes(before: &[PlatoonTask], now: &[PlatoonTask]) -> Vec<String> {
    // The kind of task: its words before any figures ("PLAN CP 2/5" and "PLAN CP 3/5" are alike).
    let kind = |t: &str| t.split(|c: char| c.is_ascii_digit()).next().unwrap_or("").trim().to_owned();
    let changed: Vec<&PlatoonTask> = now
        .iter()
        .filter(|n| match before.iter().find(|b| b.id == n.id) {
            None => true,
            Some(b) => {
                let moved = match (b.dest, n.dest) {
                    (Some(a), Some(c)) => ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt() > 100.0,
                    (None, None) => false,
                    _ => true,
                };
                moved || kind(&b.task) != kind(&n.task)
            }
        })
        .collect();
    if changed.is_empty() {
        return vec!["AI CMD: NO PLATOON'S ORDERS CHANGED.".into()];
    }
    let mut out: Vec<String> = changed
        .iter()
        .take(4)
        .map(|n| match n.dest {
            Some(d) => format!("{}: NOW {}, TO {}", n.callsign, n.task, format::grid(d)),
            None => format!("{}: NOW {}", n.callsign, n.task),
        })
        .collect();
    if changed.len() > 4 {
        out.push(format!("+{} MORE: CHECK EACH PLATOON", changed.len() - 4));
    }
    out
}

#[cfg(test)]
mod ai_change_tests {
    use super::*;

    fn t(id: u32, task: &str, dest: Option<[f64; 2]>) -> PlatoonTask {
        PlatoonTask { id: PlatoonId(id), callsign: id.to_string(), task: task.into(), dest }
    }

    #[test]
    fn the_radio_names_what_the_ai_changed_four_at_most() {
        let before: Vec<_> = (1..=6).map(|i| t(i, "HALTED", None)).collect();
        assert_eq!(ai_changes(&before, &before), vec!["AI CMD: NO PLATOON'S ORDERS CHANGED.".to_string()]);
        let mut now = before.clone();
        now[1] = t(2, "SET IN BATTLE POSITION", Some([1000.0, 2000.0]));
        let lines = ai_changes(&before, &now);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("2: NOW SET IN BATTLE POSITION, TO "), "{lines:?}");
        // Progress along the same plan is no change; a new destination is.
        let a = vec![t(1, "PLAN CP 2/5", Some([0.0, 0.0]))];
        assert_eq!(ai_changes(&a, &[t(1, "PLAN CP 3/5", Some([50.0, 0.0]))]).len(), 1);
        assert!(ai_changes(&a, &[t(1, "PLAN CP 3/5", Some([50.0, 0.0]))])[0].starts_with("AI CMD: NO"));
        assert!(ai_changes(&a, &[t(1, "PLAN CP 3/5", Some([500.0, 0.0]))])[0].starts_with("1: NOW"));
        let all: Vec<_> = (1..=6).map(|i| t(i, "MOVING", Some([0.0, 0.0]))).collect();
        let lines = ai_changes(&before, &all);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[4], "+2 MORE: CHECK EACH PLATOON");
    }
}
