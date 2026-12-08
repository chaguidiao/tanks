use serde::{Deserialize, Serialize};

/// A scenario: map, date, sides and starting units. Lives in `data/scenarios/<id>.ron`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioDef {
    pub id: String,
    pub name: String,
    /// Scenario date (year, month, day). Decides which vehicles exist (era is data).
    pub date: (i32, u8, u8),
    /// Local time at start, seconds after midnight.
    pub start_time_s: u32,
    pub map: MapRef,
    pub seed: u64,
    pub sides: Vec<SideDef>,
    #[serde(default)]
    pub objectives: Vec<ObjectiveDef>,
    #[serde(default)]
    pub victory: Option<VictoryDef>,
    /// Situation and mission text for the scenario select screen (plain, terse).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub briefing: Option<String>,
    #[serde(default, skip_serializing_if = "WeatherDef::is_default")]
    pub weather: WeatherDef,
    /// Re-arm events: off-map LOGPACs that refill platoons or batteries at a set time (M8c, C4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logistics: Vec<LogisticsEventDef>,
    /// Arcade assists in force (quick battles; plan QB-QUICK-BATTLE-WORKSHOP §6).
    #[serde(default, skip_serializing_if = "is_no_assists")]
    pub assists: crate::Assists,
    /// Realism options (M8e2): fratricide and own-position lag.
    #[serde(default, skip_serializing_if = "is_plain")]
    pub realism: crate::Realism,
    /// Place in the campaign list and difficulty (TODO I4); unordered scenarios list after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<CampaignEntry>,
    /// Configured vehicles the units may name as `<base>~<config>` (plan
    /// QB-QUICK-BATTLE-WORKSHOP §3), resolved by `DataSet::with_configs` before the sim starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configs: Vec<crate::VehicleConfig>,
    /// The quick-battle setup this scenario was generated from (REMATCH, briefing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated: Option<crate::BattleParams>,
}

fn is_no_assists(a: &crate::Assists) -> bool {
    !a.any()
}

fn is_plain(r: &crate::Realism) -> bool {
    !r.any()
}

/// A scheduled off-map resupply (a LOGPAC from the trains, FM 17-15 (1996) / ATP 3-20.15 (2025)
/// sustainment): at `at_s` the side's listed platoons (or battery) are refilled at once. Applied
/// by the sim as a generated command, so replays regenerate it (DESIGN.md §14 #14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogisticsEventDef {
    /// Seconds after the scenario start.
    pub at_s: f64,
    /// Index of the side.
    pub side: usize,
    /// Platoon callsigns refilled; empty = every platoon of the side. Unused for `Battery`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platoons: Vec<String>,
    pub kind: LogisticsKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogisticsKind {
    /// Each vehicle gets `fraction` of its full load of every round type and of its smoke salvos
    /// (whole rounds, rounded down), never more than the full load.
    Rearm { fraction: f64 },
    /// Each vehicle gets `fraction` of its fuel capacity, never more than a full tank.
    Refuel { fraction: f64 },
    /// The side's battery `callsign` receives `he` and `smoke` rounds.
    Battery {
        callsign: String,
        #[serde(default)]
        he: u32,
        #[serde(default)]
        smoke: u32,
    },
}

/// Weather and sky at the scenario (DESIGN.md decision 20). The preset (`data/combat/weather.ron`)
/// sets visibility, precipitation and cloud; the date, local time and latitude fix the sun.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherDef {
    /// Direction the wind blows from (deg, compass).
    #[serde(default)]
    pub wind_from_deg: f64,
    #[serde(default)]
    pub wind_speed_mps: f64,
    #[serde(default = "default_preset")]
    pub preset: String,
    /// Latitude of the map centre (deg, north positive).
    #[serde(default = "default_latitude")]
    pub latitude_deg: f64,
    /// Moon illumination, 0 = new, 1 = full (assumed above the horizon all night).
    #[serde(default)]
    pub moon_phase: f64,
    /// Climate whose monthly table sets water level and ice from the date
    /// (`data/terrain/seasons.ron`, TODO H5); `None` = the table's default climate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub climate: Option<String>,
    /// Ice on rivers and lakes (cm), overriding the climate's month (a cold spell, a thaw).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ice_cm: Option<f64>,
    /// Water-depth factor overriding the climate's month (a flood, a drought).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_level: Option<f64>,
    /// Scheduled changes during the battle (TODO J11), in time order; empty = the weather holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<WeatherChangeDef>,
}

/// A change of the weather during the scenario (TODO J11): from `at_s` seconds after the start
/// the preset is `preset`, and the wind what is given (else it keeps blowing as before). The
/// change is a front passing: it takes effect at once, like the start weather.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherChangeDef {
    /// Seconds after the scenario start.
    pub at_s: f64,
    /// Weather preset id (`data/combat/weather.ron`).
    pub preset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_from_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_speed_mps: Option<f64>,
}

fn default_preset() -> String {
    "clear".into()
}

fn default_latitude() -> f64 {
    50.0
}

impl Default for WeatherDef {
    fn default() -> Self {
        Self {
            wind_from_deg: 0.0,
            wind_speed_mps: 0.0,
            preset: default_preset(),
            latitude_deg: default_latitude(),
            moon_phase: 0.0,
            climate: None,
            ice_cm: None,
            water_level: None,
            changes: Vec::new(),
        }
    }
}

impl WeatherDef {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A scenario's place in the campaign list (TODO I4, J2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignEntry {
    /// 1 = first.
    pub order: u32,
    pub difficulty: Difficulty,
}

/// How hard a scenario is for the player (judged from AI-against-AI batches and hand play).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Difficulty {
    Training,
    Standard,
    Hard,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Training => "TRAINING",
            Difficulty::Standard => "STANDARD",
            Difficulty::Hard => "HARD",
        }
    }
}

/// A named terrain objective (circle).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectiveDef {
    pub name: String,
    pub centre: [f64; 2],
    pub radius_m: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VictoryDef {
    /// Scenario length (s).
    pub time_limit_s: f64,
    /// Objective whose holder at the end wins; ties go to the defender.
    #[serde(default)]
    pub objective: Option<String>,
    /// Index of the attacking side.
    pub attacker: usize,
    /// A side that loses this fraction of its tanks loses at once.
    pub destroyed_fraction: f64,
    /// Meeting engagement (quick battles): no attacker; either side holding the objective
    /// uncontested for the seize time wins, and at the time limit the holder wins, else a draw.
    /// `attacker` is then unused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub meeting: bool,
}

/// Commander-level AI plan for a side (DESIGN.md §9.1): tasks per platoon, executed with the
/// side's doctrine pack templates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiPlan {
    pub tasks: Vec<AiTask>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiTask {
    /// Platoon callsigns assigned to the task.
    pub platoons: Vec<String>,
    pub mission: Mission,
    /// Seconds after start before the task begins.
    #[serde(default)]
    pub start_s: f64,
    /// Hold the task at its start position until the side's picture shows a live contact (a
    /// reconnaissance report), but no later than `latest_s` (FM 3-98: the main
    /// body moves once reconnaissance has found the enemy).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release_on_contact: bool,
    /// Latest release time (s since the scenario start) for `release_on_contact`; `None` = wait
    /// for contact only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_s: Option<f64>,
}

/// A battle position: a circle with the direction of the expected threat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattlePosition {
    pub centre: [f64; 2],
    pub radius_m: f64,
    pub facing_deg: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Mission {
    /// Attack along an axis of advance to an objective.
    Attack { axis: Vec<[f64; 2]>, objective: String },
    /// Occupy and hold a battle position. `alternates` are the supplementary / alternate
    /// positions the platoons displace to, in order, when the doctrine's trigger is met
    /// (ATP 3-20.15 ch. 5).
    Defend {
        centre: [f64; 2],
        radius_m: f64,
        facing_deg: f64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        alternates: Vec<BattlePosition>,
        /// Objective this task holds: once it has displaced to its last position and the enemy
        /// reaches the objective, it counter-attacks onto it (FM 3-90: counterattack to retake
        /// lost ground). None: it stays on its last position, as in a delay.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counterattack: Option<String>,
    },
    /// Reconnaissance: move ahead of the main body along the axis, stop at the first contact (or
    /// at the end of the axis) and observe from the position (FM 3-98).
    Recon { axis: Vec<[f64; 2]>, observe: BattlePosition },
    /// Hold an assembly position; when the objective is contested or the side has lost too much,
    /// counter-attack onto the objective (ATP 3-90.5 / FM 3-90: the reserve is committed at the
    /// decisive point).
    Reserve { assembly: BattlePosition, objective: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapRef {
    /// Map id under `data/maps/<id>`.
    pub id: String,
    /// Recipe used to generate the map if it does not exist yet.
    pub recipe: String,
    pub seed: u64,
    pub size_m: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SideDef {
    pub name: String,
    /// Doctrine pack id (`data/doctrine/<pack>`).
    pub doctrine: String,
    /// Optional per-side tech override: pretend the side lives in this year.
    #[serde(default)]
    pub tech_year: Option<i32>,
    pub units: Vec<UnitDef>,
    /// Commander AI plan (used when the side is not player-controlled).
    #[serde(default)]
    pub ai: Option<AiPlan>,
    /// Batteries available to call for fire (not on the map as vehicles).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fire_support: Vec<BatteryAssign>,
    /// Supply points the side's platoons can be sent to (M8c, service-station resupply).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supply_points: Vec<SupplyPointDef>,
    /// Crew quality of the side's vehicles (TODO Q7; `data/combat/crew.ron` level id); None =
    /// trained (the vehicle data as written).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crew: Option<String>,
    /// Crew quality per platoon (TODO V1: an operation's platoons gain experience apart):
    /// (platoon id, `crew.ron` level id), overriding `crew` for that platoon's vehicles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platoon_crew: Vec<(String, String)>,
    /// The unit maintenance collection point (TODO C6; FM 17-15 (1996)): recovery vehicles tow
    /// immobilised vehicles here; None = where the recovery vehicles are when told to recover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_point: Option<[f64; 2]>,
    /// Obstacles the side has built (M8d): known to it from the start, to the enemy once seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub obstacles: Vec<ObstacleDef>,
    /// Bridges the side has prepared for demolition (M8d; TERRAIN.md §5.2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub demolitions: Vec<DemolitionDef>,
    /// Ground jammers and direction finders the side runs against the enemy's nets (M8e, plan
    /// M8E-RECON-COMMS §3; E9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jammers: Vec<JammerAssign>,
    /// Weapon-locating radars of the side (M8f2, TODO F13): they locate enemy batteries as they
    /// fire, for counter-battery fire.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radars: Vec<RadarAssign>,
    /// Attack aircraft and attack helicopters on call (plan AIR-SUPPORT §8).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub air_support: Vec<crate::AirAssign>,
}

/// A weapon-locating radar given to a side (class in `data/combat/fires.ron`), with the centre of
/// its search sector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadarAssign {
    pub radar: String,
    pub callsign: String,
    pub position: [f64; 2],
    /// Centre of the search sector (compass deg).
    pub facing_deg: f64,
}

/// A jammer or direction-finding station given to a side (E9): class (`data/combat/comms.ron`),
/// position and when it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JammerAssign {
    pub class: String,
    pub callsign: String,
    pub at: [f64; 2],
    /// Switched on at this time (s after the start); None = from the start unless `on_contact`.
    #[serde(default)]
    pub on_at_s: Option<f64>,
    /// Switched on when the side first has an enemy contact.
    #[serde(default)]
    pub on_contact: bool,
}

/// A bridge prepared for demolition (plan M8D-ENGINEERS §4; FM 90-7 (1994) reserved demolition
/// targets): the bridge nearest `at` is blown at the first trigger met; none listed = never.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemolitionDef {
    /// A point on or by the bridge (local map metres).
    pub at: [f64; 2],
    /// Blown at this time (s after the start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_s: Option<f64>,
    /// Blown when the side sends this code word (its doctrine pack's list).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_word: Option<String>,
    /// Blown when an enemy the side has seen comes within this distance of the bridge (m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_within_m: Option<f64>,
}

/// An obstacle placed for a side (docs/plans/M8D-ENGINEERS.md §2): a band along a line, its kind
/// from `data/combat/obstacles.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObstacleDef {
    /// Obstacle kind id (`ditch`, `wire`, `abatis`, `teeth`, `minefield`).
    pub kind: String,
    /// The line of the obstacle (local map metres), at least two points; a minefield's line is
    /// its front, the field lying across it.
    pub points: Vec<[f64; 2]>,
    /// Width of the band across the line (a minefield's depth), else the kind's default (m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_m: Option<f64>,
    /// Depth of a ditch or height of a wall, else the kind's default (m).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_m: Option<f64>,
    /// Minefields: (mine type id, linear density in mines per metre of front; FM 20-32 ch. 2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mines: Vec<(String, f64)>,
    /// Known to the other sides from the start: reported by reconnaissance or intelligence
    /// before the battle (TODO D10; FM 3-34.2 (2000) ch. 2, obstacle intelligence).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reported: bool,
}

/// A supply point placed for a side: a scenario item with a stock, not an entity
/// (docs/plans/M8C-LOGISTICS.md). Anything not listed is not stocked, unless `unlimited`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupplyPointDef {
    pub callsign: String,
    /// Local map metres.
    pub position: [f64; 2],
    /// Stocks everything without limit (training scenarios).
    #[serde(default)]
    pub unlimited: bool,
    #[serde(default)]
    pub fuel_l: f64,
    /// Rounds by ammo id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<(String, u32)>,
    #[serde(default)]
    pub smoke_salvos: u32,
}

/// A battery placed for a side (`data/combat/fires.ron`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryAssign {
    pub callsign: String,
    /// Battery type id.
    pub battery: String,
    /// Where the guns are (local map metres); fixes the range to a target.
    pub position: [f64; 2],
    /// Override the type's stock of HE rounds.
    #[serde(default)]
    pub he_rounds: Option<u32>,
    #[serde(default)]
    pub smoke_rounds: Option<u32>,
    /// Override the type's basic loads in the trains (C3 resupply); 0 = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resupplies: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitDef {
    pub callsign: String,
    /// Vehicle type id; empty for a squad.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub vehicle: String,
    /// Squad type id (`data/infantry`); the unit is then a squad, not a vehicle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub squad: Option<String>,
    /// Callsign of the carrier a squad starts in. Its platoon then defaults to the carrier's
    /// platoon callsign plus `-D` (plan M8B-INFANTRY §6), and `position` is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mounted_in: Option<String>,
    /// Position in local map metres (x east, y north).
    pub position: [f64; 2],
    /// Compass heading, degrees clockwise from north.
    pub heading_deg: f64,
    /// Platoon callsign; units sharing it form a platoon in listed order (vehicle 1 leads).
    #[serde(default)]
    pub platoon: Option<String>,
    /// A supply truck's cargo, instead of its type's default (M8c tailgate resupply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo: Option<CargoAssign>,
    /// Starts with this fraction of each main-gun round type (rounded down) and of its smoke
    /// salvos: a unit that has already fought (M8c). None = full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ammo_fraction: Option<f64>,
    /// Starts with this fraction of its fuel. None = full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuel_fraction: Option<f64>,
    /// Mine plough or roller fitted (`data/combat/obstacles.ron` kits; M8d breaching).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kit: Option<String>,
}

/// Cargo listed for one supply truck in a scenario: replaces the default fill (rounds its side
/// carries). Not capped by the type's capacity, like a supply point's stock.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CargoAssign {
    #[serde(default)]
    pub fuel_l: f64,
    /// Rounds by ammo id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<(String, u32)>,
    #[serde(default)]
    pub smoke_salvos: u32,
}
