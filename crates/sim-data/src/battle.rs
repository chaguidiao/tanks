//! Quick-battle parameters (plan QB-QUICK-BATTLE-WORKSHOP §2): what the player sets on the
//! QUICK BATTLE screen. Every field is concrete; the screen's RANDOMISE fills them, and the
//! generator (`battlegen`) turns them plus `seed` into an ordinary `ScenarioDef`.

use serde::{Deserialize, Serialize};

use crate::MapRef;

/// The player's mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BattleMission {
    /// The player attacks a defended objective.
    Attack,
    /// The player defends an objective against an attack.
    Defend,
    /// Both sides advance on the same objective.
    Meeting,
    /// The player attacks a thinner enemy screen that displaces (FM 3-90: reconnaissance in
    /// force, the enemy as a security zone that fights and falls back).
    ReconInForce,
    /// The player delays forward of the objective against a stronger enemy and falls back onto
    /// it (FM 3-90 ch. 12, delay; TODO Q7).
    Delay,
    /// The player defends against an attack in two echelons, the second some minutes behind the
    /// first (FM 100-2-1 (1984) ch. 5, first and second echelons; TODO Q7).
    Waves,
}

impl BattleMission {
    pub const ALL: [BattleMission; 6] = [
        BattleMission::Attack,
        BattleMission::Defend,
        BattleMission::Meeting,
        BattleMission::ReconInForce,
        BattleMission::Delay,
        BattleMission::Waves,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BattleMission::Attack => "ATTACK",
            BattleMission::Defend => "DEFEND",
            BattleMission::Meeting => "MEETING ENGAGEMENT",
            BattleMission::ReconInForce => "RECON IN FORCE",
            BattleMission::Delay => "DELAY",
            BattleMission::Waves => "DEFEND AGAINST WAVES",
        }
    }

    /// Does the player's side attack?
    pub fn player_attacks(self) -> bool {
        matches!(self, BattleMission::Attack | BattleMission::ReconInForce)
    }

    /// Does the player's side defend (the enemy attacks the objective)?
    pub fn player_defends(self) -> bool {
        matches!(self, BattleMission::Defend | BattleMission::Delay | BattleMission::Waves)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DayTime {
    /// First light: the start is set where the sun is 3 deg below the horizon, rising.
    Dawn,
    Day,
    /// Last light: the sun about 2 deg above the horizon, setting.
    Dusk,
    Night,
}

impl DayTime {
    pub const ALL: [DayTime; 4] = [DayTime::Dawn, DayTime::Day, DayTime::Dusk, DayTime::Night];

    pub fn label(self) -> &'static str {
        match self {
            DayTime::Dawn => "DAWN",
            DayTime::Day => "DAY",
            DayTime::Dusk => "DUSK",
            DayTime::Night => "NIGHT",
        }
    }
}

/// Enemy strength against the player's force, counted in fighting vehicles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Strength {
    /// The historical minimum planning ratio for the mission (FM 3-90-1 (2013); `battlegen`
    /// has the table): 3:1 against a defence, 1:3 in a defence, 1:1 in a meeting.
    Doctrinal,
    /// Two thirds of the doctrinal ratio.
    Weak,
    /// One and a half times the doctrinal ratio.
    Strong,
    /// As many vehicles as the player whatever the mission.
    Even,
}

impl Strength {
    pub const ALL: [Strength; 4] = [Strength::Doctrinal, Strength::Weak, Strength::Strong, Strength::Even];

    pub fn label(self) -> &'static str {
        match self {
            Strength::Doctrinal => "DOCTRINAL",
            Strength::Weak => "WEAK",
            Strength::Strong => "STRONG",
            Strength::Even => "EVEN",
        }
    }
}

/// What the automatic enemy force is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mix {
    Tanks,
    /// Mechanised platoons with dismounts, every second platoon tanks.
    Mech,
    /// Two tank platoons to one mechanised, with a recon section when attacking.
    Combined,
}

impl Mix {
    pub const ALL: [Mix; 3] = [Mix::Tanks, Mix::Mech, Mix::Combined];

    pub fn label(self) -> &'static str {
        match self {
            Mix::Tanks => "TANKS",
            Mix::Mech => "MECHANISED",
            Mix::Combined => "COMBINED ARMS",
        }
    }
}

/// One platoon the player picked: a template from the side's order of battle and optionally
/// the vehicle that fills it (a vehicle id, or a configured `<base>~<config>` id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatoonPick {
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle: Option<String>,
    /// Fewer vehicles than the template (an operation's platoon short of its losses, TODO V1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u8>,
    /// Crew quality of this platoon (`crew.ron` level id), over the side's (TODO V1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crew: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoForce {
    pub strength: Strength,
    pub mix: Mix,
    /// The vehicle (or `<base>~<config>`) for the force's tank platoons instead of the
    /// order of battle's choice: what-if matchups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tank: Option<String>,
    /// The same for the mechanised platoons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mech: Option<String>,
    /// The ratio times this percentage (TODO V1: an operation's enemy worn down by earlier
    /// battles); None = 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_pct: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceParams {
    /// Doctrine pack id; its `orbat.ron` gives the templates.
    pub doctrine: String,
    /// The side's technology year, if not the battle's (CLAUDE.md rule 6: per-side overrides).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tech_year: Option<i32>,
    /// Platoons picked by hand, in order.
    #[serde(default)]
    pub platoons: Vec<PlatoonPick>,
    /// Instead of `platoons`: built from the other side's force by ratio and mix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoForce>,
    /// A battery in support.
    #[serde(default)]
    pub battery: bool,
    /// A minefield in front of the position when this side defends.
    #[serde(default)]
    pub obstacles: bool,
    /// Attack helicopters and close air support on call, from the pack's order of battle by year
    /// (plan AIR-SUPPORT §8); the other side then gets its organic air defence.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub air: bool,
    /// A weapon-locating radar behind the position, from the pack's order of battle by year
    /// (TODO F13/F14): it locates the enemy's batteries when they fire.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub radar: bool,
    /// An engineer platoon and breaching kits on the first tank platoon, from the pack's order of
    /// battle (TODO D13e).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub engineers: bool,
    /// Crew quality level (TODO Q7); None = trained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crew: Option<String>,
}

/// Arcade assists (plan §6): each changes parameters only, never what the player can see, and
/// is listed in the briefing and on every result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assists {
    /// The player side's report and order delays set to the doctrine's minimum.
    #[serde(default)]
    pub fast_reports: bool,
    /// An unlimited supply point in the player's zone.
    #[serde(default)]
    pub full_resupply: bool,
    /// A 20-minute battle with the forces placed closer.
    #[serde(default)]
    pub short_battle: bool,
}

impl Assists {
    pub fn any(&self) -> bool {
        self.fast_reports || self.full_resupply || self.short_battle
    }

    /// Names of the assists in force, for briefings and results.
    pub fn names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.fast_reports {
            v.push("FAST REPORTS");
        }
        if self.full_resupply {
            v.push("FULL RESUPPLY");
        }
        if self.short_battle {
            v.push("SHORT BATTLE");
        }
        v
    }
}

/// Realism options that change every engagement, off unless a scenario or the player turns them
/// on (M8e2, roadmap R2): authored balance is tuned without them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Realism {
    /// Crews can mistake friends for enemies (TODO E5): own vehicles are detected like enemies
    /// and engaged unless identified or seen where the side's picture puts its own units.
    #[serde(default)]
    pub fratricide: bool,
    /// Own units show where they last reported, by the era's position reporting (TODO E6),
    /// instead of exactly.
    #[serde(default)]
    pub position_lag: bool,
}

impl Realism {
    pub fn any(&self) -> bool {
        self.fratricide || self.position_lag
    }

    pub fn names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.fratricide {
            v.push("FRATRICIDE");
        }
        if self.position_lag {
            v.push("POSITION LAG");
        }
        v
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattleParams {
    /// Placement seed (axis, objective choice, wind); also the scenario's sim seed.
    pub seed: u64,
    pub map: MapRef,
    pub mission: BattleMission,
    pub year: i32,
    #[serde(default = "default_month")]
    pub month: u8,
    pub time: DayTime,
    /// Weather preset id (`data/combat/weather.ron`).
    pub weather: String,
    /// Battle length (min).
    pub length_min: u32,
    pub player: ForceParams,
    pub enemy: ForceParams,
    #[serde(default)]
    pub assists: Assists,
    /// Realism options (M8e2).
    #[serde(default)]
    pub realism: Realism,
    /// Configured vehicles the platoon picks name (`<base>~<config>`); the generated scenario
    /// carries those its units use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configs: Vec<crate::VehicleConfig>,
    /// The battle's number in an operation (TODO V1): its end hands the result back to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<u32>,
}

fn default_month() -> u8 {
    6
}

impl BattleParams {
    /// A first setup: a 1983 defence on `demo`, two Blue tank platoons (M1, 105 mm) against a
    /// doctrinal Red combined-arms attack (T-72A): an even technical match (DESIGN.md §13.1 M7e),
    /// so the battle is decided by the defence.
    pub fn example() -> Self {
        Self {
            seed: 1,
            map: MapRef { id: "demo".into(), recipe: "rolling-farmland".into(), seed: 42, size_m: 8000.0 },
            mission: BattleMission::Defend,
            year: 1983,
            month: 6,
            time: DayTime::Day,
            weather: "clear".into(),
            length_min: 45,
            player: ForceParams {
                doctrine: "western-combined".into(),
                tech_year: None,
                platoons: vec![
                    PlatoonPick { template: "tank".into(), vehicle: None, count: None, crew: None },
                    PlatoonPick { template: "tank".into(), vehicle: None, count: None, crew: None },
                ],
                auto: None,
                battery: true,
                obstacles: false,
                air: false,
                radar: false,
                engineers: false,
                crew: None,
            },
            enemy: ForceParams {
                doctrine: "generic-opfor".into(),
                tech_year: None,
                platoons: Vec::new(),
                auto: Some(AutoForce {
                    strength: Strength::Doctrinal,
                    mix: Mix::Combined,
                    tank: None,
                    mech: None,
                    scale_pct: None,
                }),
                battery: true,
                obstacles: true,
                air: false,
                radar: false,
                engineers: false,
                crew: None,
            },
            assists: Assists::default(),
            realism: Realism::default(),
            configs: Vec::new(),
            operation: None,
        }
    }

    pub fn player_year(&self) -> i32 {
        self.player.tech_year.unwrap_or(self.year)
    }

    pub fn enemy_year(&self) -> i32 {
        self.enemy.tech_year.unwrap_or(self.year)
    }
}
