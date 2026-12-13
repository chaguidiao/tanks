//! QUICK BATTLE setup screen (plan `docs/plans/QB-QUICK-BATTLE-WORKSHOP.md` §5): value rows for
//! the battle, both forces, support and assists; a preview generated in the background on the
//! selected map; START, SAVE AS SCENARIO, and the what-if batch (AI against AI over many sim
//! seeds on the same generated battle, with a baseline to compare against).
//!
//! The screen only edits `BattleParams`; `battlegen` makes the scenario and `analysis` runs the
//! batch, so the client stays thin (CLAUDE.md).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use analysis::{Aggregate, BattleResult};
use sim_data::{
    AutoForce, BattleMission, BattleParams, DataSet, DayTime, MapRef, Mix, PlatoonPick, PlatoonRole, ScenarioDef,
    Strength, VehicleClass, VehicleConfig,
};
use terrain::bake::BakedMap;

use crate::hud::{self, Button, Look, Rect};
use crate::menu::{self, Backdrop, Previews};
use crate::render::{Frame, Input, Key, P2};
use crate::style;

/// The map the preview worker holds, shared so START and the batch need not load it again.
pub type MapCache = Arc<Mutex<Option<(String, Arc<BakedMap>)>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Mission,
    Map,
    Year,
    Month,
    Time,
    Weather,
    Length,
    Seed,
    PArty,
    EArty,
    Air,
    Obstacles,
    Radars,
    Engineers,
    Fast,
    Resupply,
    Short,
    Fratricide,
    Lag,
    Runs,
    PSide,
    PTech,
    PCrew,
    /// Seed of a map generated from a recipe (TODO Q7, J1).
    MapSeed,
    Platoon(usize),
    AddPlatoon,
    ESide,
    ETech,
    ECrew,
    Strength,
    Mix,
    ETank,
    EMech,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QAction {
    Step(Field, i32),
    Lock(Field),
    Back,
    Randomise,
    Workshop,
    Batch,
    Baseline,
    Csv,
    Save,
    Start,
}

/// What the app does after a frame of the setup screen.
pub enum Request {
    Back,
    /// Start the battle: the parameters and the map if the preview already holds it.
    Start(Box<BattleParams>, Option<Arc<BakedMap>>),
    /// Open the workshop on this platoon's vehicle (None: on the first platoon's).
    Workshop(Option<usize>),
}

const PLATOONS_MAX: usize = 4;
const LENGTHS: [u32; 6] = [15, 20, 30, 45, 60, 90];
const RUNS: [u32; 5] = [4, 8, 16, 32, 64];
const YEARS: (i32, i32) = (1980, 2030);

const ROW_H: f32 = 26.0;
const ROW_STEP: f32 = 30.0;
const HEAD_H: f32 = 28.0;
const LOCK_W: f32 = 24.0;
const STEP_W: f32 = 26.0;
const TOP: f32 = 120.0;

fn col_a() -> (f32, f32) {
    (40.0, 500.0)
}

fn col_b() -> (f32, f32) {
    (556.0, 520.0)
}

fn right(screen: P2) -> Rect {
    let x = 1092.0;
    Rect::new(x, TOP, (screen[0] - 40.0 - x).max(300.0), screen[1] - TOP - 100.0)
}

/// AIR SUPPORT row values (plan AIR-SUPPORT §8): which sides have aircraft on call.
const AIR: [(bool, bool, &str); 4] =
    [(false, false, "NONE"), (true, false, "OWN"), (false, true, "ENEMY"), (true, true, "BOTH")];

fn air_label(p: &BattleParams) -> &'static str {
    AIR.iter().find(|a| (a.0, a.1) == (p.player.air, p.enemy.air)).map_or("NONE", |a| a.2)
}

fn step_air(p: &mut BattleParams, d: i32) {
    let i = AIR.iter().position(|a| (a.0, a.1) == (p.player.air, p.enemy.air)).unwrap_or(0) as i32;
    let (own, enemy, _) = AIR[(i + d).rem_euclid(AIR.len() as i32) as usize];
    p.player.air = own;
    p.enemy.air = enemy;
}

/// Fields that RANDOMISE may change (the rest are the player's choice or technical).
fn randomisable(f: Field) -> bool {
    matches!(
        f,
        Field::Mission
            | Field::Map
            | Field::Year
            | Field::Month
            | Field::Time
            | Field::Weather
            | Field::Seed
            | Field::Platoon(_)
            | Field::Strength
            | Field::Mix
            | Field::ETank
            | Field::EMech
    )
}

/// Preview worker: generates the battle for the latest parameters on its own thread.
pub(crate) struct Preview {
    pub(crate) tx: mpsc::Sender<BattleParams>,
    pub(crate) rx: mpsc::Receiver<(BattleParams, Result<ScenarioDef, String>)>,
    pub(crate) sent: Option<BattleParams>,
}

impl Preview {
    pub(crate) fn spawn(data_dir: PathBuf, ds: Arc<DataSet>, cache: MapCache) -> Self {
        let (tx, wrx) = mpsc::channel::<BattleParams>();
        let (wtx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(mut p) = wrx.recv() {
                while let Ok(q) = wrx.try_recv() {
                    p = q;
                }
                let r = map_for(&data_dir, &ds, &cache, &p.map).and_then(|m| battlegen::generate(&p, &ds, &m));
                if wtx.send((p, r)).is_err() {
                    break;
                }
            }
        });
        Self { tx, rx, sent: None }
    }
}

/// The map from the cache, else loaded (or generated and baked) and cached.
fn map_for(data_dir: &std::path::Path, ds: &DataSet, cache: &MapCache, m: &MapRef) -> Result<Arc<BakedMap>, String> {
    if let Some((id, map)) = cache.lock().map_err(|e| e.to_string())?.as_ref()
        && id == &m.id
    {
        return Ok(map.clone());
    }
    let map = Arc::new(terragen::workflow::ensure_map(data_dir, ds, m, |_| {}).map_err(|e| e.to_string())?);
    *cache.lock().map_err(|e| e.to_string())? = Some((m.id.clone(), map.clone()));
    Ok(map)
}

enum BatchMsg {
    Done(Box<BattleResult>),
    Failed(String),
}

/// A what-if batch: the same generated battle run AI against AI over `total` sim seeds.
struct Batch {
    rx: mpsc::Receiver<BatchMsg>,
    total: u32,
    results: Vec<BattleResult>,
    error: Option<String>,
    label: String,
}

impl Batch {
    fn spawn(p: BattleParams, n: u32, data_dir: PathBuf, ds: Arc<DataSet>, cache: MapCache, label: String) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let run = || -> Result<(), String> {
                let map = map_for(&data_dir, &ds, &cache, &p.map)?;
                let sc = battlegen::generate(&p, &ds, &map)?;
                // Same battle, only the dice change; runs in parallel, each one deterministic.
                let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4) as u32;
                let handles: Vec<_> = (0..workers)
                    .map(|w| {
                        let (sc, ds, map, tx) = (sc.clone(), ds.clone(), map.clone(), tx.clone());
                        std::thread::spawn(move || {
                            for k in (w..n).step_by(workers as usize) {
                                let mut s = sc.clone();
                                s.seed = sc.seed.wrapping_mul(1000).wrapping_add(k as u64);
                                let msg = match analysis::run(&s, ds.clone(), map.clone(), None) {
                                    Ok(r) => BatchMsg::Done(Box::new(r)),
                                    Err(e) => BatchMsg::Failed(e),
                                };
                                if tx.send(msg).is_err() {
                                    return;
                                }
                            }
                        })
                    })
                    .collect();
                for h in handles {
                    let _ = h.join();
                }
                Ok(())
            };
            if let Err(e) = run() {
                let _ = tx.send(BatchMsg::Failed(e));
            }
        });
        Self { rx, total: n, results: Vec::new(), error: None, label }
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                BatchMsg::Done(r) => self.results.push(*r),
                BatchMsg::Failed(e) => self.error = Some(e.to_uppercase()),
            }
        }
        self.results.sort_by_key(|r| r.seed);
    }

    fn done(&self) -> bool {
        self.error.is_some() || self.results.len() as u32 >= self.total
    }
}

/// A titled group of rows.
type Group = (&'static str, Vec<Field>);

pub struct QuickSetup {
    pub p: BattleParams,
    maps: Vec<MapRef>,
    /// The player's saved configurations (the workshop's).
    pub configs: Vec<VehicleConfig>,
    locks: BTreeSet<Field>,
    focus: usize,
    preview: Preview,
    shown: Option<(BattleParams, Result<ScenarioDef, String>)>,
    pub cache: MapCache,
    batch: Option<Batch>,
    baseline: Option<(String, Aggregate)>,
    runs: u32,
    pub status: String,
    roll: u64,
    data_dir: PathBuf,
    ds: Arc<DataSet>,
    /// Recipes a new map can be generated from (TODO Q7, J1), and the seed it uses.
    recipes: Vec<String>,
    gen_seed: u64,
}

/// Generated maps are named after their recipe and seed (TODO Q7, J1): `ensure_map` generates and
/// bakes one the first time it is asked for.
fn generated_map(recipe: &str, seed: u64) -> MapRef {
    MapRef { id: format!("gen-{recipe}-{seed}"), recipe: recipe.to_owned(), seed, size_m: 8000.0 }
}

fn is_generated(m: &MapRef) -> bool {
    m.id.starts_with("gen-") && !m.recipe.is_empty()
}

impl QuickSetup {
    pub fn new(data_dir: PathBuf, ds: Arc<DataSet>, saved: Option<BattleParams>, configs: Vec<VehicleConfig>) -> Self {
        let mut maps = DataSet::scenario_maps(&data_dir);
        // Imported real-world maps on this machine (TERRAIN.md §7).
        for m in terragen::workflow::imported_maps(&data_dir) {
            if !maps.iter().any(|s| s.id == m.id) {
                maps.push(m);
            }
        }
        let mut p = saved.unwrap_or_else(BattleParams::example);
        // Recipes for new maps; the test recipe is left out.
        let mut recipes: Vec<String> = std::fs::read_dir(data_dir.join("recipes"))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().into_owned()))
                    .filter(|s| !s.contains("test"))
                    .collect()
            })
            .unwrap_or_default();
        recipes.sort();
        let gen_seed = if is_generated(&p.map) { p.map.seed } else { 1 };
        if !maps.iter().any(|m| m.id == p.map.id)
            && !(is_generated(&p.map) && recipes.contains(&p.map.recipe))
            && let Some(m) = maps.first()
        {
            p.map = m.clone();
        }
        let cache: MapCache = Arc::new(Mutex::new(None));
        let preview = Preview::spawn(data_dir.clone(), ds.clone(), cache.clone());
        let mut q = Self {
            p,
            maps,
            configs,
            locks: BTreeSet::new(),
            focus: 0,
            preview,
            shown: None,
            cache,
            batch: None,
            baseline: None,
            runs: 16,
            status: String::new(),
            roll: 0x5eed,
            data_dir,
            ds,
            recipes,
            gen_seed,
        };
        q.sanitize();
        q
    }

    /// Field a configuration saved in the workshop in platoon `k`, in the template of its class.
    pub fn field_config(&mut self, ds: &DataSet, cfg: &VehicleConfig, k: usize) {
        let role = match ds.vehicle(&cfg.base).map(|v| v.class) {
            Some(VehicleClass::Ifv) => PlatoonRole::Mech,
            Some(VehicleClass::Recon) => PlatoonRole::Recon,
            _ => PlatoonRole::Tank,
        };
        let template = ds.orbat(&self.p.player.doctrine).and_then(|o| o.of_role(role)).map(|t| t.id.clone());
        if let (Some(t), Some(pk)) = (template, self.p.player.platoons.get_mut(k)) {
            *pk = PlatoonPick { template: t, vehicle: Some(cfg.id()), count: None, crew: None };
        }
        self.sanitize();
        self.status = if self.p.player.platoons.get(k).and_then(|p| p.vehicle.as_ref()) == Some(&cfg.id()) {
            format!("PLATOON {} FIELDS {}", k + 1, cfg.name)
        } else {
            format!("{} IS NOT IN SERVICE IN {}", cfg.name, self.year_of(false))
        };
    }

    /// The preview has generated (so the map is on disk).
    pub fn map_ready(&self) -> bool {
        self.shown.is_some()
    }

    /// The parameters with the saved configurations the picks name.
    fn params(&self) -> BattleParams {
        let mut p = self.p.clone();
        let used: Vec<String> = p
            .player
            .platoons
            .iter()
            .filter_map(|x| x.vehicle.clone())
            .chain(p.enemy.auto.iter().flat_map(|a| a.tank.iter().chain(a.mech.iter()).cloned()))
            .collect();
        p.configs = self.configs.iter().filter(|c| used.contains(&c.id())).cloned().collect();
        p
    }

    fn fields(&self) -> (Vec<Group>, Vec<Group>) {
        let a = vec![
            (
                "BATTLE",
                vec![
                    Field::Mission,
                    Field::Map,
                    Field::MapSeed,
                    Field::Year,
                    Field::Month,
                    Field::Time,
                    Field::Weather,
                    Field::Length,
                    Field::Seed,
                ],
            ),
            (
                "SUPPORT",
                vec![Field::PArty, Field::EArty, Field::Air, Field::Obstacles, Field::Radars, Field::Engineers],
            ),
            ("ASSISTS (LISTED ON EVERY RESULT)", vec![Field::Fast, Field::Resupply, Field::Short]),
        ];
        let mut force = vec![Field::PSide, Field::PTech, Field::PCrew];
        force.extend((0..self.p.player.platoons.len()).map(Field::Platoon));
        if self.p.player.platoons.len() < PLATOONS_MAX {
            force.push(Field::AddPlatoon);
        }
        let b = vec![
            ("YOUR FORCE", force),
            (
                "ENEMY (COMPUTER)",
                vec![Field::ESide, Field::ETech, Field::ECrew, Field::Strength, Field::Mix, Field::ETank, Field::EMech],
            ),
            ("REALISM", vec![Field::Fratricide, Field::Lag]),
            ("WHAT-IF BATCH", vec![Field::Runs]),
        ];
        (a, b)
    }

    fn flat(&self) -> Vec<Field> {
        let (a, b) = self.fields();
        a.into_iter().chain(b).flat_map(|g| g.1).collect()
    }

    fn label(f: Field) -> String {
        match f {
            Field::Mission => "MISSION".into(),
            Field::Map => "MAP".into(),
            Field::Year => "YEAR".into(),
            Field::Month => "MONTH".into(),
            Field::Time => "TIME OF DAY".into(),
            Field::Weather => "WEATHER".into(),
            Field::Length => "TIME LIMIT".into(),
            Field::Seed => "SEED".into(),
            Field::MapSeed => "MAP SEED".into(),
            Field::PArty => "YOUR ARTILLERY".into(),
            Field::EArty => "ENEMY ARTILLERY".into(),
            Field::Air => "AIR SUPPORT".into(),
            Field::Obstacles => "DEFENDER MINEFIELD".into(),
            Field::Radars => "COUNTER-BATTERY RADARS".into(),
            Field::Engineers => "ENGINEERS".into(),
            Field::Fast => "FAST REPORTS".into(),
            Field::Resupply => "FULL RESUPPLY".into(),
            Field::Short => "SHORT BATTLE".into(),
            Field::Fratricide => "FRATRICIDE".into(),
            Field::Lag => "POSITION LAG".into(),
            Field::Runs => "RUNS".into(),
            Field::PSide => "SIDE".into(),
            Field::PTech => "TECH YEAR".into(),
            Field::PCrew | Field::ECrew => "CREWS".into(),
            Field::Platoon(i) => format!("PLATOON {}", i + 1),
            Field::AddPlatoon => "ADD PLATOON".into(),
            Field::ESide => "SIDE".into(),
            Field::ETech => "TECH YEAR".into(),
            Field::Strength => "STRENGTH".into(),
            Field::Mix => "MIX".into(),
            Field::ETank => "TANKS".into(),
            Field::EMech => "MECHANISED".into(),
        }
    }

    fn tip(f: Field) -> &'static str {
        match f {
            Field::Mission => "ATTACK, DEFEND, MEETING ENGAGEMENT OR RECON IN FORCE AGAINST A SCREEN THAT FALLS BACK",
            Field::Map => {
                "BUILT-IN MAPS (ONE NOT YET ON DISK IS GENERATED FROM ITS RECIPE FIRST), MAPS IMPORTED ON THIS MACHINE, AND NEW MAPS FROM A RECIPE"
            }
            Field::MapSeed => {
                "A NEW MAP'S SEED: EACH SEED IS A DIFFERENT MAP FROM THE SAME RECIPE (GENERATED AND BAKED ONCE, A FEW SECONDS)"
            }
            Field::Year => "THE DATE DECIDES WHAT EXISTS: VEHICLES, ROUNDS, SIGHTS, ERA",
            Field::Time => "DAWN AND DUSK FROM THE SUN AT 50 N; NIGHT MAKES THERMAL SIGHTS DECISIVE",
            Field::Seed => "PLACEMENT AND DICE: THE SAME SETUP AND SEED GIVE THE SAME BATTLE",
            Field::Radars => {
                "EACH SIDE GETS A WEAPON-LOCATING RADAR IF ITS ORDER OF BATTLE HAS ONE IN SERVICE AT ITS YEAR: IT LOCATES ENEMY BATTERIES FROM THEIR FIRING"
            }
            Field::Air => {
                "ATTACK HELICOPTERS AND CLOSE AIR SUPPORT ON CALL BY YEAR; A SIDE FACING AIR GETS ITS AIR DEFENCE"
            }
            Field::Obstacles => "A MINEFIELD ACROSS THE ATTACKER'S ROUTE IN FRONT OF THE DEFENDER",
            Field::Engineers => {
                "EACH SIDE GETS AN ENGINEER PLATOON AND MINE PLOUGHS, ROLLERS OR LINE CHARGES ON ITS FIRST TANK PLATOON, BY YEAR: THEY BREACH IN THE ATTACK AND LAY OBSTACLES IN THE DEFENCE"
            }
            Field::Fast => "YOUR REPORTS AND ORDERS TAKE THE DOCTRINE'S SHORTEST DELAY",
            Field::Resupply => "AN UNLIMITED SUPPLY POINT BEHIND YOUR START",
            Field::Short => "A 20-MINUTE BATTLE WITH THE FORCES PLACED CLOSER",
            Field::Fratricide => "CREWS CAN TAKE FRIENDS FOR ENEMIES: WEAPONS TIGHT FIRES ONLY ON IDENTIFIED ENEMY",
            Field::Lag => "OWN UNITS SHOW WHERE THEY LAST REPORTED, BY THE ERA'S POSITION REPORTING",
            Field::Runs => "HOW MANY TIMES RUN BATCH PLAYS THIS BATTLE AI AGAINST AI",
            Field::PTech | Field::ETech => "PRETEND THE SIDE LIVES IN ANOTHER YEAR: THE WAY TO ASK FOR ANACHRONISMS",
            Field::PCrew | Field::ECrew => {
                "CREW QUALITY: GREEN CREWS LAY SLOWER, AIM WORSE AND SPOT LATER; VETERANS BETTER (DATABASE: CREW.RON)"
            }
            Field::Platoon(_) => {
                "PLATOON TYPE AND VEHICLE (AUTO: THE SIDE'S STANDARD FOR THE YEAR); W OPENS THE WORKSHOP"
            }
            Field::AddPlatoon => "ADD A PLATOON (UP TO FOUR)",
            Field::Strength => "ENEMY VEHICLES AGAINST YOURS: DOCTRINAL = FM 3-90-1 PLANNING RATIO FOR THE MISSION",
            Field::Mix => "WHAT THE ENEMY FORCE IS MADE OF",
            Field::ETank | Field::EMech => "THE ENEMY'S VEHICLE FOR THESE PLATOONS (AUTO: ITS STANDARD FOR THE YEAR)",
            _ => "",
        }
    }

    fn year_of(&self, enemy: bool) -> i32 {
        if enemy { self.p.enemy_year() } else { self.p.player_year() }
    }

    /// Vehicle choices for a platoon role in `year`: AUTO, the order of battle's preferred
    /// types, every other type of the class (either side's: what-if matchups), then saved
    /// configurations of those types.
    fn vehicle_options(&self, pack: &str, role: PlatoonRole, year: i32) -> Vec<Option<String>> {
        let ds = &self.ds;
        let class = match role {
            PlatoonRole::Tank => VehicleClass::Mbt,
            PlatoonRole::Mech => VehicleClass::Ifv,
            PlatoonRole::Recon => VehicleClass::Recon,
        };
        let ok = |id: &str| {
            ds.vehicle(id).is_some_and(|v| {
                v.class == class && v.in_service.contains(year) && (role != PlatoonRole::Mech || v.troops.is_some())
            })
        };
        let mut out: Vec<Option<String>> = vec![None];
        if let Some(t) = ds.orbat(pack).and_then(|o| o.of_role(role)) {
            out.extend(t.prefer.iter().filter(|v| ok(v)).map(|v| Some(v.clone())));
        }
        for v in ds.vehicles.iter().filter(|v| ok(&v.id)) {
            if !out.contains(&Some(v.id.clone())) {
                out.push(Some(v.id.clone()));
            }
        }
        for c in &self.configs {
            if ok(&c.base) && ds.resolve(c).is_ok_and(|v| v.in_service.contains(year)) {
                out.push(Some(c.id()));
            }
        }
        out
    }

    /// Display name of a vehicle or configuration id.
    fn vehicle_name(&self, id: &str) -> String {
        match id.split_once(sim_data::CONFIG_SEP) {
            Some((b, c)) => format!("{} ({c})", self.ds.vehicle(b).map_or(b.to_uppercase(), |v| v.name.clone())),
            None => self.ds.vehicle(id).map_or(id.to_uppercase(), |v| v.name.clone()),
        }
    }

    /// Platoon choices: every (template, vehicle) of the side, then REMOVE.
    fn platoon_options(&self) -> Vec<Option<PlatoonPick>> {
        let pack = &self.p.player.doctrine;
        let year = self.year_of(false);
        let mut out = Vec::new();
        if let Some(o) = self.ds.orbat(pack) {
            for t in &o.templates {
                for v in self.vehicle_options(pack, t.role, year) {
                    out.push(Some(PlatoonPick { template: t.id.clone(), vehicle: v, count: None, crew: None }));
                }
            }
        }
        if self.p.player.platoons.len() > 1 {
            out.push(None);
        }
        out
    }

    /// Drop picks that no longer exist after a change (year, side, deleted configuration).
    fn sanitize(&mut self) {
        let pack = self.p.player.doctrine.clone();
        let year = self.year_of(false);
        let picks = self.p.player.platoons.clone();
        for (i, pk) in picks.iter().enumerate() {
            let role = self.ds.orbat(&pack).and_then(|o| o.template(&pk.template)).map(|t| t.role);
            match role {
                None => {
                    self.p.player.platoons[i] =
                        PlatoonPick { template: "tank".into(), vehicle: None, count: None, crew: None }
                }
                Some(r) => {
                    if !self.vehicle_options(&pack, r, year).contains(&pk.vehicle) {
                        self.p.player.platoons[i].vehicle = None;
                    }
                }
            }
        }
        if self.p.player.platoons.is_empty() {
            self.p.player.platoons.push(PlatoonPick {
                template: "tank".into(),
                vehicle: None,
                count: None,
                crew: None,
            });
        }
        let epack = self.p.enemy.doctrine.clone();
        let ey = self.year_of(true);
        let tanks = self.vehicle_options(&epack, PlatoonRole::Tank, ey);
        let mech = self.vehicle_options(&epack, PlatoonRole::Mech, ey);
        let a = self.p.enemy.auto.get_or_insert(AutoForce {
            strength: Strength::Doctrinal,
            mix: Mix::Combined,
            tank: None,
            mech: None,
            scale_pct: None,
        });
        if !tanks.contains(&a.tank) {
            a.tank = None;
        }
        if !mech.contains(&a.mech) {
            a.mech = None;
        }
        self.p.enemy.platoons.clear();
        // One minefield setting for whichever side defends.
        self.p.enemy.obstacles = self.p.player.obstacles;
        self.p.enemy.radar = self.p.player.radar;
        self.p.enemy.engineers = self.p.player.engineers;
        if self.focus >= self.flat().len() {
            self.focus = self.flat().len() - 1;
        }
    }

    fn on(b: bool) -> String {
        if b { "ON".into() } else { "OFF".into() }
    }

    fn value(&self, f: Field) -> String {
        let p = &self.p;
        let auto = p.enemy.auto.as_ref();
        match f {
            Field::Mission => p.mission.label().into(),
            Field::Map if p.map.recipe.is_empty() => format!("{} (IMPORTED)", p.map.id.to_uppercase()),
            Field::Map if is_generated(&p.map) => format!("NEW {} MAP", p.map.recipe.to_uppercase().replace('-', " ")),
            Field::MapSeed if is_generated(&p.map) => p.map.seed.to_string(),
            Field::MapSeed => "-".into(),
            Field::Map => format!("{} ({})", p.map.id.to_uppercase(), p.map.recipe.to_uppercase().replace('-', " ")),
            Field::Year => p.year.to_string(),
            Field::Month => ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
                [p.month.clamp(1, 12) as usize - 1]
                .into(),
            Field::Time => p.time.label().into(),
            Field::Weather => {
                self.ds.weather.preset(&p.weather).map_or(p.weather.to_uppercase(), |w| w.name.to_uppercase())
            }
            Field::Length => format!("{} MIN", p.length_min),
            Field::Seed => p.seed.to_string(),
            Field::PArty => Self::on(p.player.battery),
            Field::EArty => Self::on(p.enemy.battery),
            Field::Air => air_label(p).into(),
            Field::Obstacles => Self::on(p.player.obstacles),
            Field::Radars => Self::on(p.player.radar),
            Field::Engineers => Self::on(p.player.engineers),
            Field::Fast => Self::on(p.assists.fast_reports),
            Field::Resupply => Self::on(p.assists.full_resupply),
            Field::Short => Self::on(p.assists.short_battle),
            Field::Fratricide => Self::on(p.realism.fratricide),
            Field::Lag => Self::on(p.realism.position_lag),
            Field::Runs => self.runs.to_string(),
            Field::PSide => self.pack_name(&p.player.doctrine),
            Field::ESide => self.pack_name(&p.enemy.doctrine),
            Field::PTech => p.player.tech_year.map_or("SAME".into(), |y| y.to_string()),
            Field::ETech => p.enemy.tech_year.map_or("SAME".into(), |y| y.to_string()),
            Field::PCrew => self.crew_name(&p.player.crew),
            Field::ECrew => self.crew_name(&p.enemy.crew),
            Field::Platoon(i) => {
                let Some(pk) = p.player.platoons.get(i) else { return String::new() };
                let orbat = self.ds.orbat(&p.player.doctrine);
                let t = orbat.and_then(|o| o.template(&pk.template));
                let n = t.map_or(0, |t| t.vehicles);
                let veh = match &pk.vehicle {
                    Some(v) => self.vehicle_name(v),
                    None => t
                        .and_then(|t| battlegen::forces::vehicle_for(t, self.year_of(false), &self.ds))
                        .map_or("NONE IN SERVICE".into(), |v| format!("{} (AUTO)", self.vehicle_name(&v))),
                };
                format!("{} · {n} × {veh}", t.map_or(pk.template.to_uppercase(), |t| t.name.clone()))
            }
            Field::AddPlatoon => "+".into(),
            Field::Strength => auto.map_or("-".into(), |a| {
                let r = battlegen::forces::ratio(p.mission, a.strength);
                let ratio = if r >= 1.0 { format!("{r:.1}:1") } else { format!("1:{:.1}", 1.0 / r) };
                format!("{} ({ratio} VEHICLES)", a.strength.label())
            }),
            Field::Mix => auto.map_or("-".into(), |a| a.mix.label().into()),
            Field::ETank => auto.and_then(|a| a.tank.clone()).map_or("AUTO".into(), |v| self.vehicle_name(&v)),
            Field::EMech => auto.and_then(|a| a.mech.clone()).map_or("AUTO".into(), |v| self.vehicle_name(&v)),
        }
    }

    /// Crew level name; none = trained (TODO Q7).
    fn crew_name(&self, c: &Option<String>) -> String {
        let id = c.as_deref().unwrap_or("trained");
        self.ds.crew.level(id).map_or(id.to_uppercase(), |l| l.name.clone())
    }

    /// Next crew level; trained is stored as none.
    fn step_crew(&self, c: &Option<String>, d: i32) -> Option<String> {
        let ids: Vec<String> = self.ds.crew.levels.iter().map(|l| l.id.clone()).collect();
        if ids.is_empty() {
            return None;
        }
        let cur = c.clone().unwrap_or_else(|| "trained".into());
        let next = Self::step_index(&ids, &cur, d);
        (next != "trained").then_some(next)
    }

    fn pack_name(&self, id: &str) -> String {
        let side = self.ds.orbat(id).map_or(String::new(), |o| o.side_name.clone());
        let name = self.ds.doctrine_pack(id).map_or(id.to_uppercase(), |d| d.name.to_uppercase());
        format!("{side} · {name}")
    }

    fn step_index<T: PartialEq + Clone>(list: &[T], cur: &T, d: i32) -> T {
        let n = list.len() as i32;
        let i = list.iter().position(|x| x == cur).map_or(0, |i| i as i32);
        list[((i + d) % n + n) as usize % n as usize].clone()
    }

    fn step(&mut self, f: Field, d: i32) {
        let packs: Vec<String> = self.ds.orbats.iter().map(|o| o.pack.clone()).collect();
        let presets: Vec<String> = self.ds.weather.presets.iter().map(|w| w.id.clone()).collect();
        match f {
            Field::Mission => self.p.mission = Self::step_index(&BattleMission::ALL, &self.p.mission, d),
            Field::Map if !self.maps.is_empty() => {
                let mut all = self.maps.clone();
                all.extend(self.recipes.iter().map(|r| generated_map(r, self.gen_seed)));
                self.p.map = Self::step_index(&all, &self.p.map, d);
            }
            Field::MapSeed if is_generated(&self.p.map) => {
                self.gen_seed = (self.gen_seed as i64 + d as i64).max(1) as u64;
                self.p.map = generated_map(&self.p.map.recipe.clone(), self.gen_seed);
            }
            Field::Year => self.p.year = (self.p.year + d).clamp(YEARS.0, YEARS.1),
            Field::Month => self.p.month = ((self.p.month as i32 - 1 + d).rem_euclid(12) + 1) as u8,
            Field::Time => self.p.time = Self::step_index(&DayTime::ALL, &self.p.time, d),
            Field::Weather if !presets.is_empty() => self.p.weather = Self::step_index(&presets, &self.p.weather, d),
            Field::Length => self.p.length_min = Self::step_index(&LENGTHS, &self.p.length_min, d),
            Field::Seed => self.p.seed = (self.p.seed as i64 + d as i64).max(1) as u64,
            Field::PArty => self.p.player.battery = !self.p.player.battery,
            Field::EArty => self.p.enemy.battery = !self.p.enemy.battery,
            Field::Air => step_air(&mut self.p, d),
            Field::Obstacles => self.p.player.obstacles = !self.p.player.obstacles,
            Field::Radars => self.p.player.radar = !self.p.player.radar,
            Field::Engineers => self.p.player.engineers = !self.p.player.engineers,
            Field::Fast => self.p.assists.fast_reports = !self.p.assists.fast_reports,
            Field::Resupply => self.p.assists.full_resupply = !self.p.assists.full_resupply,
            Field::Short => self.p.assists.short_battle = !self.p.assists.short_battle,
            Field::Fratricide => self.p.realism.fratricide = !self.p.realism.fratricide,
            Field::Lag => self.p.realism.position_lag = !self.p.realism.position_lag,
            Field::Runs => self.runs = Self::step_index(&RUNS, &self.runs, d),
            Field::PSide if !packs.is_empty() => {
                self.p.player.doctrine = Self::step_index(&packs, &self.p.player.doctrine, d);
            }
            Field::ESide if !packs.is_empty() => {
                self.p.enemy.doctrine = Self::step_index(&packs, &self.p.enemy.doctrine, d)
            }
            Field::PTech => self.p.player.tech_year = Self::step_tech(self.p.player.tech_year, self.p.year, d),
            Field::ETech => self.p.enemy.tech_year = Self::step_tech(self.p.enemy.tech_year, self.p.year, d),
            Field::PCrew => self.p.player.crew = self.step_crew(&self.p.player.crew, d),
            Field::ECrew => self.p.enemy.crew = self.step_crew(&self.p.enemy.crew, d),
            Field::Platoon(i) => {
                let opts = self.platoon_options();
                let cur = self.p.player.platoons.get(i).cloned();
                match Self::step_index(&opts, &cur, d) {
                    Some(pk) => self.p.player.platoons[i] = pk,
                    None => {
                        self.p.player.platoons.remove(i);
                    }
                }
            }
            Field::AddPlatoon if self.p.player.platoons.len() < PLATOONS_MAX => {
                let last = self.p.player.platoons.last().cloned();
                self.p.player.platoons.push(last.unwrap_or(PlatoonPick {
                    template: "tank".into(),
                    vehicle: None,
                    count: None,
                    crew: None,
                }));
            }
            Field::Strength | Field::Mix | Field::ETank | Field::EMech => {
                let epack = self.p.enemy.doctrine.clone();
                let ey = self.year_of(true);
                let tanks = self.vehicle_options(&epack, PlatoonRole::Tank, ey);
                let mech = self.vehicle_options(&epack, PlatoonRole::Mech, ey);
                if let Some(a) = self.p.enemy.auto.as_mut() {
                    match f {
                        Field::Strength => a.strength = Self::step_index(&Strength::ALL, &a.strength, d),
                        Field::Mix => a.mix = Self::step_index(&Mix::ALL, &a.mix, d),
                        Field::ETank => a.tank = Self::step_index(&tanks, &a.tank, d),
                        _ => a.mech = Self::step_index(&mech, &a.mech, d),
                    }
                }
            }
            _ => {}
        }
        self.sanitize();
    }

    fn step_tech(t: Option<i32>, year: i32, d: i32) -> Option<i32> {
        match t {
            None => Some((year + d).clamp(1970, YEARS.1)),
            Some(y) if y + d == year => None,
            Some(y) => Some((y + d).clamp(1970, YEARS.1)),
        }
    }

    fn next_roll(&mut self, n: u64) -> u64 {
        self.roll = terrain::noise::hash_u64(self.roll.wrapping_add(0x9e37_79b9_7f4a_7c15));
        self.roll % n.max(1)
    }

    /// RANDOMISE: unlocked fields take random values (a seeded stream of the screen's own).
    fn randomise(&mut self) {
        self.roll ^= self.p.seed.wrapping_mul(0x2545_f491_4f6c_dd1d);
        for f in self.flat() {
            if self.locks.contains(&f) || !randomisable(f) {
                continue;
            }
            match f {
                Field::Year => self.p.year = YEARS.0 + self.next_roll((2025 - YEARS.0 + 1) as u64) as i32,
                Field::Seed => self.p.seed = 1 + self.next_roll(9999),
                Field::Platoon(i) => {
                    let opts = self.platoon_options();
                    let pick: Vec<_> = opts.into_iter().flatten().filter(|o| o.vehicle.is_none()).collect();
                    let k = self.next_roll(pick.len() as u64) as usize;
                    if let Some(pk) = pick.get(k) {
                        self.p.player.platoons[i] = pk.clone();
                    }
                }
                _ => {
                    let k = self.next_roll(12) as i32;
                    self.step(f, k);
                }
            }
            self.sanitize();
        }
        self.status = "RANDOMISED (LOCKED ROWS KEPT)".into();
    }

    pub fn buttons(&self, screen: P2) -> Vec<Button<QAction>> {
        let mut out = Vec::new();
        let flat = self.flat();
        let (a, b) = self.fields();
        for ((x, w), groups) in [(col_a(), a), (col_b(), b)] {
            let mut y = TOP;
            for (_, fields) in groups {
                y += HEAD_H;
                for f in fields {
                    let k = flat.iter().position(|x| *x == f).unwrap_or(0);
                    let lockable = randomisable(f);
                    let rw = w - LOCK_W - 2.0 - 2.0 * (STEP_W + 2.0);
                    if lockable {
                        let locked = self.locks.contains(&f);
                        out.push(
                            Button::new(
                                Rect::new(x, y, LOCK_W, ROW_H),
                                Look::Bar,
                                if locked { "L" } else { "·" },
                                QAction::Lock(f),
                            )
                            .active(locked)
                            .tip("LOCK: RANDOMISE KEEPS THIS ROW (L)"),
                        );
                    }
                    let rx = x + LOCK_W + 2.0;
                    out.push(
                        Button::new(Rect::new(rx, y, rw, ROW_H), Look::Row, Self::label(f), QAction::Step(f, 1))
                            .value(self.value(f))
                            .tip(Self::tip(f))
                            .active(k == self.focus),
                    );
                    let sx = rx + rw + 2.0;
                    out.push(
                        Button::new(Rect::new(sx, y, STEP_W, ROW_H), Look::Bar, "-", QAction::Step(f, -1)).key("-"),
                    );
                    out.push(
                        Button::new(
                            Rect::new(sx + STEP_W + 2.0, y, STEP_W, ROW_H),
                            Look::Bar,
                            "+",
                            QAction::Step(f, 1),
                        )
                        .key("="),
                    );
                    y += ROW_STEP;
                }
            }
        }
        let y = screen[1] - 80.0;
        let done = self.batch.as_ref().is_some_and(|b| b.done() && !b.results.is_empty());
        let running = self.batch.as_ref().is_some_and(|b| !b.done());
        let ready = self.shown.as_ref().is_some_and(|(p, r)| p == &self.params() && r.is_ok());
        let items: [(&str, QAction, &'static str, bool, &str); 8] = [
            ("BACK", QAction::Back, "ESC", true, "MAIN MENU (THE SETUP IS KEPT)"),
            ("RANDOMISE", QAction::Randomise, "R", true, "NEW VALUES FOR EVERY UNLOCKED ROW"),
            (
                "WORKSHOP",
                QAction::Workshop,
                "W",
                true,
                "CONFIGURE THE FOCUSED PLATOON'S VEHICLE: GUN, SIGHTS, ARMOUR, ERA, ROUNDS",
            ),
            (
                "RUN BATCH",
                QAction::Batch,
                "B",
                !running,
                "PLAY THIS BATTLE AI AGAINST AI, RUNS TIMES, AND SHOW THE RESULTS",
            ),
            ("KEEP AS BASELINE", QAction::Baseline, "K", done, "COMPARE THE NEXT BATCH WITH THIS ONE"),
            ("EXPORT CSV", QAction::Csv, "X", done, "ONE ROW PER RUN AND SIDE, NEXT TO THE OPTIONS FILE"),
            ("SAVE SCENARIO", QAction::Save, "S", ready, "WRITE THE GENERATED BATTLE TO DATA/SCENARIOS (<ID>-CUSTOM)"),
            ("START", QAction::Start, "ENTER", true, "TAKE COMMAND"),
        ];
        let mut x = 40.0;
        for (label, a, key, en, tip) in items {
            let bw = if label == "START" {
                200.0
            } else {
                hud::text_w(label, style::FONT_M).max(70.0) + hud::text_w(key, style::FONT_S) + 44.0
            };
            let r =
                if label == "START" { Rect::new(screen[0] - 240.0, y, 200.0, 38.0) } else { Rect::new(x, y, bw, 38.0) };
            if label != "START" {
                x += bw + 8.0;
            }
            out.push(Button::new(r, Look::Menu, label, a).key(key).enabled(en).tip(tip));
        }
        out
    }

    /// One frame of input. Returns what the app should do.
    pub fn update(&mut self, inp: &Input) -> Option<Request> {
        if self.preview.sent.as_ref() != Some(&self.params()) {
            let p = self.params();
            let _ = self.preview.tx.send(p.clone());
            self.preview.sent = Some(p);
        }
        while let Ok(r) = self.preview.rx.try_recv() {
            self.shown = Some(r);
        }
        if let Some(b) = &mut self.batch {
            let was = b.done();
            b.poll();
            if b.done() && !was {
                self.status = match &b.error {
                    Some(_) => "BATCH FAILED".into(),
                    None => format!("BATCH OF {} DONE: K KEEPS IT AS THE BASELINE, X EXPORTS CSV", b.total),
                };
            }
        }
        let flat = self.flat();
        let b = self.buttons(inp.screen);
        let mut a = hud::clicked(&b, inp.mouse, inp.left_pressed);
        let f = flat.get(self.focus).copied().unwrap_or(Field::Mission);
        if inp.right_pressed
            && let Some(Button { action: QAction::Step(g, _), .. }) = hud::hovered(&b, inp.mouse)
        {
            a = Some(QAction::Step(*g, -1));
        }
        for (k, act) in [
            (Key::Escape, QAction::Back),
            (Key::Enter, QAction::Start),
            (Key::Char('r'), QAction::Randomise),
            (Key::Char('w'), QAction::Workshop),
            (Key::Char('b'), QAction::Batch),
            (Key::Char('k'), QAction::Baseline),
            (Key::Char('x'), QAction::Csv),
            (Key::Char('s'), QAction::Save),
            (Key::Char('l'), QAction::Lock(f)),
            (Key::Minus, QAction::Step(f, -1)),
            (Key::Left, QAction::Step(f, -1)),
            (Key::Equal, QAction::Step(f, 1)),
            (Key::Right, QAction::Step(f, 1)),
        ] {
            if inp.hit(k) {
                a = Some(act);
            }
        }
        let n = flat.len();
        if inp.hit(Key::Down) || inp.hit(Key::PageDown) || inp.hit(Key::Tab) {
            self.focus = (self.focus + 1) % n;
        }
        if inp.hit(Key::Up) || inp.hit(Key::PageUp) {
            self.focus = (self.focus + n - 1) % n;
        }
        let a = a?;
        // A click on a disabled button does nothing; keys check the same flags.
        if b.iter().any(|x| x.action == a && !x.enabled) {
            return None;
        }
        match a {
            QAction::Step(g, d) => {
                if let Some(k) = flat.iter().position(|x| *x == g) {
                    self.focus = k;
                }
                self.step(g, d);
                self.status.clear();
            }
            QAction::Lock(g) if randomisable(g) => {
                if !self.locks.remove(&g) {
                    self.locks.insert(g);
                }
            }
            QAction::Lock(_) => {}
            QAction::Back => return Some(Request::Back),
            QAction::Randomise => self.randomise(),
            QAction::Workshop => {
                let at = match flat.get(self.focus) {
                    Some(Field::Platoon(i)) => Some(*i),
                    _ => None,
                };
                return Some(Request::Workshop(at));
            }
            QAction::Batch => {
                let label = self.batch_label();
                self.batch = Some(Batch::spawn(
                    self.params(),
                    self.runs,
                    self.data_dir.clone(),
                    self.ds.clone(),
                    self.cache.clone(),
                    label,
                ));
                self.status = format!("BATCH OF {} RUNNING", self.runs);
            }
            QAction::Baseline => {
                if let Some(b) = &self.batch {
                    self.baseline = Some((b.label.clone(), Aggregate::of(&b.results)));
                    self.status = "BASELINE KEPT: CHANGE A ROW AND RUN BATCH AGAIN TO COMPARE".into();
                }
            }
            QAction::Csv => self.export_csv(),
            QAction::Save => self.save_scenario(),
            QAction::Start => {
                let map = self
                    .cache
                    .lock()
                    .ok()
                    .and_then(|c| c.as_ref().filter(|(id, _)| id == &self.p.map.id).map(|(_, m)| m.clone()));
                return Some(Request::Start(Box::new(self.params()), map));
            }
        }
        None
    }

    fn batch_label(&self) -> String {
        let own: Vec<String> = (0..self.p.player.platoons.len()).map(|i| self.value(Field::Platoon(i))).collect();
        format!(
            "{} {} {} · {} VS {} {}",
            self.p.year,
            self.p.mission.label(),
            self.p.map.id.to_uppercase(),
            own.join(" + "),
            self.value(Field::Strength),
            self.value(Field::ETank)
        )
    }

    fn export_csv(&mut self) {
        let Some(b) = &self.batch else { return };
        let Some(path) = crate::userdata::batch_csv() else {
            self.status = "NO CONFIG DIRECTORY FOR THE CSV".into();
            return;
        };
        let mut lines = vec![analysis::CSV_HEADER.to_owned()];
        for r in &b.results {
            lines.extend(analysis::csv_rows(r));
        }
        self.status = match std::fs::write(&path, lines.join("\n") + "\n") {
            Ok(()) => format!("WROTE {}", path.display()),
            Err(e) => format!("CSV NOT WRITTEN: {e}"),
        };
    }

    fn save_scenario(&mut self) {
        let Some((_, Ok(def))) = &self.shown else { return };
        let mut def = def.clone();
        def.id.push_str("-custom");
        def.name.push_str(&format!(" {} (CUSTOM)", def.seed));
        self.status = match DataSet::save_scenario(&self.data_dir, &def) {
            Ok(p) => format!("SAVED {} (SCENARIOS LIST)", p.display()),
            Err(e) => format!("NOT SAVED: {e}"),
        };
    }

    pub fn draw(&self, f: &mut Frame, bd: &Backdrop, inp: &Input, pv: &Previews) {
        let screen = inp.screen;
        bd.draw(f, screen);
        menu::heading(
            f,
            40.0,
            50.0,
            "QUICK BATTLE",
            "SET UP A BATTLE ON A BUILT-IN, IMPORTED OR NEW MAP; THE GENERATOR PLACES BOTH SIDES",
        );
        let (a, b) = self.fields();
        for ((x, w), groups) in [(col_a(), a), (col_b(), b)] {
            let mut y = TOP;
            for (head, fields) in groups {
                f.text(head, x, y + 8.0, style::FONT, style::AMBER);
                f.line([x, y + 22.0], [x + w, y + 22.0], 1.0, style::PANEL_EDGE);
                y += HEAD_H + fields.len() as f32 * ROW_STEP;
            }
        }
        let r = right(screen);
        hud::panel(f, r);
        match &self.batch {
            Some(bt) => self.draw_batch(f, bt, r),
            None => self.draw_preview(f, r, pv),
        }
        let bs = self.buttons(screen);
        menu::draw_buttons(f, &bs, inp.mouse, screen);
        let help = "UP/DOWN ROW   LEFT/RIGHT OR -/= VALUE   CLICK +1, RIGHT CLICK -1   L LOCK   R RANDOMISE";
        f.text(help, 40.0, screen[1] - 30.0, style::FONT_S, style::TEXT_DIM);
        if !self.status.is_empty() {
            f.text(&self.status, 40.0, screen[1] - 98.0, style::FONT_S, style::AMBER);
        }
    }

    fn draw_preview(&self, f: &mut Frame, r: Rect, pv: &Previews) {
        let (x, w) = (r.x + 16.0, r.w - 32.0);
        f.text("PREVIEW", x, r.y + 12.0, style::FONT, style::TEXT_DIM);
        let side = w.min(r.h * 0.55);
        let m = Rect::new(x, r.y + 32.0, side, side);
        pv.draw(f, &self.p.map.id, m);
        let mut y = m.y + side + 14.0;
        match &self.shown {
            None => {
                f.text("PREPARING THE MAP (FIRST USE GENERATES IT)", x, y, style::FONT_S, style::TEXT_DIM);
            }
            Some((p, _)) if p != &self.params() => {
                f.text("GENERATING...", x, y, style::FONT_S, style::TEXT_DIM);
            }
            Some((_, Err(e))) => {
                for l in menu::wrap(f, &format!("CANNOT GENERATE: {e}"), style::FONT_S, w).iter().take(6) {
                    f.text(l, x, y, style::FONT_S, style::HOSTILE);
                    y += 18.0;
                }
            }
            Some((_, Ok(def))) => {
                draw_overlay(f, def, m);
                let text = def.briefing.as_deref().unwrap_or("");
                for l in menu::wrap(f, text, style::FONT_S, w) {
                    if y > r.y + r.h - 18.0 {
                        break;
                    }
                    f.text(&l, x, y, style::FONT_S, style::TEXT);
                    y += 17.0;
                }
            }
        }
    }

    fn draw_batch(&self, f: &mut Frame, bt: &Batch, r: Rect) {
        let (x, w) = (r.x + 16.0, r.w - 32.0);
        let n = bt.results.len();
        let head =
            if bt.done() { format!("BATCH {n}/{} DONE", bt.total) } else { format!("BATCH {n}/{} RUNNING", bt.total) };
        f.text(&head, x, r.y + 12.0, style::FONT, style::AMBER);
        let mut y = r.y + 30.0;
        for l in menu::wrap(f, &bt.label, style::FONT_S, w).iter().take(3) {
            f.text(l, x, y, style::FONT_S, style::TEXT_DIM);
            y += 17.0;
        }
        if let Some(e) = &bt.error {
            for l in menu::wrap(f, e, style::FONT_S, w).iter().take(4) {
                f.text(l, x, y, style::FONT_S, style::HOSTILE);
                y += 17.0;
            }
        }
        if n == 0 {
            return;
        }
        y += 10.0;
        let g = Aggregate::of(&bt.results);
        let base = self.baseline.as_ref().map(|b| &b.1);
        let names: Vec<String> = bt.results[0].sides.iter().map(|s| s.name.clone()).collect();
        let cols = [x + 200.0, x + 310.0];
        f.text("THIS BATCH", cols[1], y, style::FONT, style::TEXT_DIM);
        if base.is_some() {
            f.text("BASELINE", cols[0], y, style::FONT, style::TEXT_DIM);
        }
        y += 18.0;
        let row = |f: &mut Frame, y: &mut f32, label: &str, this: String, then: Option<String>| {
            f.text(label, x, *y, style::FONT_S, style::TEXT_DIM);
            f.text(&this, cols[1], *y, style::FONT_S, style::TEXT);
            if let Some(t) = then {
                f.text(&t, cols[0], *y, style::FONT_S, style::TEXT_DIM);
            }
            *y += 19.0;
        };
        for (i, name) in names.iter().enumerate() {
            let wins = |a: &Aggregate| format!("{}/{}", a.wins.get(i).copied().unwrap_or(0), a.runs);
            row(f, &mut y, &format!("{name} WINS"), wins(&g), base.map(wins));
        }
        row(f, &mut y, "DRAWS", format!("{}/{}", g.draws, g.runs), base.map(|a| format!("{}/{}", a.draws, a.runs)));
        for (i, name) in names.iter().enumerate() {
            let lost = |a: &Aggregate| {
                format!(
                    "{:.1} / {}",
                    a.mean_lost.get(i).copied().unwrap_or(0.0),
                    a.vehicles.get(i).copied().unwrap_or(0)
                )
            };
            row(f, &mut y, &format!("{name} VEHICLES LOST"), lost(&g), base.map(lost));
        }
        let ex = |a: &Aggregate| {
            if a.mean_lost.first().copied().unwrap_or(0.0) > 0.0 {
                format!("{:.2}", a.exchange(0))
            } else {
                "NO OWN LOSSES".into()
            }
        };
        row(f, &mut y, &format!("EXCHANGE ({})", names[0]), ex(&g), base.map(ex));
        for (i, name) in names.iter().enumerate() {
            let hr = |a: &Aggregate| format!("{:.0} %", a.hit_rate.get(i).copied().unwrap_or(0.0) * 100.0);
            row(f, &mut y, &format!("{name} HIT RATE"), hr(&g), base.map(hr));
        }
        let end = |a: &Aggregate| format!("{:.0} MIN", a.mean_end_s / 60.0);
        row(f, &mut y, "MEAN LENGTH", end(&g), base.map(end));
        y += 8.0;
        f.text("BY TYPE: LOST / FIELDED, HITS THAT KILLED OR DISABLED", x, y, style::FONT, style::TEXT_DIM);
        y += 18.0;
        for (side, _, name, count, lost, kills) in &g.types {
            if y > r.y + r.h - 40.0 {
                break;
            }
            let c = if *side == 0 { style::FRIENDLY } else { style::HOSTILE };
            f.text(&format!("{} {}", names.get(*side).map_or("", String::as_str), name), x, y, style::FONT_S, c);
            f.text(&format!("{lost}/{count}  {kills} HITS"), cols[1] - 40.0, y, style::FONT_S, style::TEXT);
            y += 18.0;
        }
        let assists = self.p.assists.names();
        let note =
            if assists.is_empty() { "NO ASSISTS".to_owned() } else { format!("ASSISTS: {}", assists.join(", ")) };
        f.text(
            &note,
            x,
            r.y + r.h - 22.0,
            style::FONT_S,
            if assists.is_empty() { style::TEXT_DIM } else { style::AMBER },
        );
        if let Some((l, _)) = &self.baseline {
            let t = format!("BASELINE: {}", short(l, 60));
            f.text(&t, x, r.y + r.h - 40.0, style::FONT, style::TEXT_DIM);
        }
    }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { format!("{}...", s.chars().take(n - 3).collect::<String>()) }
}

/// Objective, the player's start and the enemy's direction on the preview (the enemy's
/// positions are for the player to find out).
pub(crate) fn draw_overlay(f: &mut Frame, def: &ScenarioDef, m: Rect) {
    let size = def.map.size_m.max(1.0);
    let to = |p: [f64; 2]| -> P2 { [m.x + (p[0] / size) as f32 * m.w, m.y + m.h - (p[1] / size) as f32 * m.h] };
    for o in &def.objectives {
        let c = to(o.centre);
        f.circle_lines(c, (o.radius_m / size) as f32 * m.w, style::AMBER);
        f.text(&o.name, c[0] + 8.0, c[1] - 6.0, style::FONT, style::AMBER);
    }
    for u in def.sides[0].units.iter().filter(|u| u.squad.is_none()) {
        let p = to(u.position);
        f.rect(p[0] - 2.0, p[1] - 2.0, 4.0, 4.0, style::FRIENDLY);
    }
    let centre = |s: &sim_data::SideDef| {
        let v: Vec<[f64; 2]> = s.units.iter().filter(|u| u.squad.is_none()).map(|u| u.position).collect();
        let n = v.len().max(1) as f64;
        [v.iter().map(|p| p[0]).sum::<f64>() / n, v.iter().map(|p| p[1]).sum::<f64>() / n]
    };
    // Arrow from the enemy's side of the objective toward it.
    if let Some(o) = def.objectives.first() {
        let e = centre(&def.sides[1]);
        let (dx, dy) = (e[0] - o.centre[0], e[1] - o.centre[1]);
        let d = (dx * dx + dy * dy).sqrt().max(1.0);
        let tail = [o.centre[0] + dx / d * 2500.0, o.centre[1] + dy / d * 2500.0];
        let head = [o.centre[0] + dx / d * 900.0, o.centre[1] + dy / d * 900.0];
        let (a, b) = (to(tail), to(head));
        f.line(a, b, 2.0, style::HOSTILE);
        let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
        let l = (ux * ux + uy * uy).sqrt().max(1.0);
        let (ux, uy) = (ux / l * 8.0, uy / l * 8.0);
        f.line(b, [b[0] - ux - uy * 0.6, b[1] - uy + ux * 0.6], 2.0, style::HOSTILE);
        f.line(b, [b[0] - ux + uy * 0.6, b[1] - uy - ux * 0.6], 2.0, style::HOSTILE);
        f.text("ENEMY", a[0] + 4.0, a[1] + 4.0, style::FONT, style::HOSTILE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The AIR SUPPORT row cycles NONE, OWN, ENEMY, BOTH and sets both sides' flags.
    #[test]
    fn the_air_support_row_cycles_the_sides() {
        let mut p = BattleParams::example();
        assert_eq!(air_label(&p), "NONE");
        let mut seen = Vec::new();
        for _ in 0..4 {
            step_air(&mut p, 1);
            seen.push((air_label(&p), p.player.air, p.enemy.air));
        }
        assert_eq!(seen, [("OWN", true, false), ("ENEMY", false, true), ("BOTH", true, true), ("NONE", false, false)]);
        step_air(&mut p, -1);
        assert_eq!(air_label(&p), "BOTH");
    }
}
