//! Doctrine packs (`data/doctrine/<pack>/doctrine.ron`). A scenario assigns one per side;
//! national doctrines are additional packs, never code branches (CLAUDE.md doctrine rules).

use serde::{Deserialize, Serialize};

use crate::Stat;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Formation {
    Column,
    StaggeredColumn,
    Wedge,
    Vee,
    Line,
    EchelonLeft,
    EchelonRight,
}

impl Formation {
    pub const ALL: [Formation; 7] = [
        Formation::Column,
        Formation::StaggeredColumn,
        Formation::Wedge,
        Formation::Vee,
        Formation::Line,
        Formation::EchelonLeft,
        Formation::EchelonRight,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Technique {
    Traveling,
    TravelingOverwatch,
    BoundingOverwatch,
}

/// Slot offsets in units of `spacing_m`: (right, forward) relative to the platoon leader,
/// listed in platoon order (vehicle 1 = leader).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormationDef {
    pub formation: Formation,
    pub slots: Vec<(f64, f64)>,
}

/// `inherit.ron`: a pack that keeps another pack's doctrine unchanged and fields its own order of
/// battle (`orbat.ron` beside it), e.g. a national tank fleet (decision #5: data, never code).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackInherit {
    pub id: String,
    pub name: String,
    /// Id of a built-in pack, or of a mod pack loaded earlier (mods load in name order).
    pub base: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctrinePack {
    pub id: String,
    pub name: String,
    pub source: String,
    pub formations: Vec<FormationDef>,
    pub default_formation: Formation,
    /// Interval between vehicles (m).
    pub spacing_m: Stat<f64>,
    /// Bound length for bounding overwatch (m).
    pub bound_length_m: Stat<f64>,
    /// Lead-section distance ahead of the trail section in traveling overwatch (m).
    pub overwatch_distance_m: Stat<f64>,
    /// Delay from a crew sighting to the spot report reaching the platoon/company picture (s).
    pub report_delay_min_s: Stat<f64>,
    pub report_delay_max_s: Stat<f64>,
    /// Delay for an order to be passed, acknowledged and acted on (s).
    pub order_delay_min_s: Stat<f64>,
    pub order_delay_max_s: Stat<f64>,
    /// Open fire at targets inside this range (m), FREE weapons.
    pub engagement_range_m: Stat<f64>,
    /// React to contact: halt and fight from the current position when moving.
    pub halt_on_contact: bool,
    /// Lateral spacing between vehicles in a battle position (m).
    pub bp_dispersion_m: Stat<f64>,
    /// Hits without effect on one target before the crew shifts to another it can hurt.
    pub no_effect_hits: Stat<f64>,
    /// After this long without firing at it, the crew would try that target again (s).
    pub no_effect_forget_s: Stat<f64>,
    /// Commander-level templates (OPFOR attack): distances to the objective at which the
    /// march column deploys to pre-battle and then battle formation (m).
    pub prebattle_distance_m: Stat<f64>,
    pub battle_distance_m: Stat<f64>,
    pub march_formation: Formation,
    pub prebattle_formation: Formation,
    pub battle_formation: Formation,
    /// Fraction of a platoon lost after which it stops advancing and fights in place.
    pub break_off_losses: Stat<f64>,
    /// March speeds (m/s) the commander can order on a move, fastest first; "MAX" (no
    /// limit) is always offered as well.
    #[serde(default)]
    pub speed_limits_mps: Vec<Stat<f64>>,
    /// Crews employ self-screening smoke when fired upon (ATP 3-20.15 App. F, break contact).
    pub smoke_when_engaged: bool,
    /// Distance a platoon withdraws from the threat in the break-contact drill (m).
    pub break_contact_distance_m: Stat<f64>,
    /// After a plan branch is taken, the contact drill does not halt the platoon again for this
    /// long (s): the branch is the decision for the contact in hand (FM 6-0; DESIGN.md §14 #41).
    pub branch_grace_s: Stat<f64>,
    /// How much faster than an ordered march speed a vehicle that has fallen behind its place
    /// may drive to catch up (m/s; TODO G6). None = not at all.
    #[serde(default)]
    pub catch_up_mps: Option<Stat<f64>>,
    /// March speed when none is ordered under limited visibility (TODO G6). None = formation
    /// speed day and night.
    #[serde(default)]
    pub limited_visibility: Option<LimitedVisibility>,
    /// Radios by preference (`data/combat/comms.ron`): the first in service at the side's year
    /// is the company net (M8e). None listed = single-channel.
    #[serde(default)]
    pub radios: Vec<String>,
    /// Position reporting systems by preference (`data/combat/combat_id.ron`; M8e2).
    #[serde(default)]
    pub position_reporting: Vec<String>,
    /// Combat identification aids the side's vehicles carry when in service
    /// (`data/combat/combat_id.ron`; E10). None listed = no aid.
    #[serde(default)]
    pub combat_id_aids: Vec<String>,
    /// Pre-arranged code words (FM 6-0 execution matrix): the index is the word's number on the
    /// command card (Ctrl+1..9).
    #[serde(default)]
    pub code_words: Vec<String>,
    /// Commander-level call for fire on fresh contacts; `None` = the AI never calls fire.
    #[serde(default)]
    pub fire_support: Option<FireSupportDoctrine>,
    /// Commander-level requests for air support (plan AIR-SUPPORT §8); `None` = never.
    #[serde(default)]
    pub air_support: Option<crate::AirSupportDoctrine>,
    /// Synchronised assault: platoons close up on an assault position before the shake-out.
    #[serde(default)]
    pub assault: Option<AssaultDoctrine>,
    /// Defence: displacement to alternate positions and commitment of the reserve.
    #[serde(default)]
    pub defence: Option<DefenceDoctrine>,
    /// Dismounted infantry (plan M8B-INFANTRY §6).
    pub infantry: crate::InfantryDoctrine,
    /// When the commander AI resupplies and recovers (M8c); `None` = it never does.
    #[serde(default)]
    pub logistics: Option<LogisticsDoctrine>,
    /// Course-of-action choice and re-planning by the commander AI (M8f2, TODO F1); `None` = the
    /// scenario's axis and battle position are taken as they are.
    #[serde(default)]
    pub coa: Option<CoaDoctrine>,
    /// Attacks into built-up objectives (M8f2, TODO B37, F12); `None` = squads take the near
    /// edge only and tanks stay outside.
    #[serde(default)]
    pub urban: Option<UrbanDoctrine>,
    /// The commander's breach of a known obstacle on the approach (TODO D10); `None` = only the
    /// platoon drill (bypass or breach where it meets it).
    #[serde(default)]
    pub breach: Option<BreachDoctrine>,
    /// Fires on enemy at the side's own obstacles first (TODO D10; ATP 3-90.8 (2014) ch. 1,
    /// obstacle and fire integration): a contact within this distance of an own obstacle (m).
    #[serde(default)]
    pub obstacle_fires_m: Option<Stat<f64>>,
    /// Obstacles built by the defence's engineers (TODO D12); `None` = engineers are not used to
    /// build obstacles by the commander AI.
    #[serde(default)]
    pub defence_obstacle: Option<DefenceObstacleDoctrine>,
    /// Scatterable mines fired across the enemy's approach to a defence (TODO D13d); None = the
    /// commander AI never calls them.
    #[serde(default)]
    pub defence_mines: Option<DefenceMinesDoctrine>,
    /// Scatterable mines fired on the threatened flank of an attack (TODO D13); None = the
    /// commander AI never calls them in the attack.
    #[serde(default)]
    pub attack_mines: Option<AttackMinesDoctrine>,
}

/// Flank protection in the attack (TODO D13; FM 20-32 (1998) ch. 7: in the offence, scatterable
/// mines protect the flanks of the attacking force and block the enemy's counterattack routes;
/// FM 100-2-1 (1984) ch. 12 for the Soviet mobile obstacle detachment on the flanks). Once the
/// attack has consolidated on its objective, a ready battery with mine rounds lays one field
/// beside the objective on the flank where the enemy is seen outside it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttackMinesDoctrine {
    /// The field's centre beside the objective, this far from the line of attack (m).
    pub flank_m: Stat<f64>,
    /// An enemy vehicle seen within this distance of the flank point, outside the objective,
    /// marks that flank as threatened (m).
    pub threat_m: Stat<f64>,
    /// Not fired within this distance of an own unit or of the route it has left to drive (m):
    /// the field must not block the force's own manoeuvre.
    pub own_clear_m: Stat<f64>,
    /// Volleys of the mission.
    pub volleys: u32,
}

/// A situational obstacle (TODO D13d; FM 20-32 (1998) ch. 7, FM 90-7 (1994) ch. 2): once the
/// enemy is seen coming on, the defending commander has a battery fire scatterable mines across
/// his approach, short of the engagement area, to block or turn him under the position's fire.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefenceMinesDoctrine {
    /// The field is centred this far from the battle position's centre, toward the enemy (m).
    pub distance_m: Stat<f64>,
    /// Called once an enemy vehicle is seen within this range of the position, and still beyond
    /// `distance_m` plus `margin_m` (m).
    pub trigger_m: Stat<f64>,
    pub margin_m: Stat<f64>,
    /// Volleys of the mission.
    pub volleys: u32,
}

/// An obstacle the commander has its engineers build in front of a battle position (TODO D12;
/// FM 90-7 (1994) ch. 1-2 and ATP 3-90.8 (2014) ch. 1: obstacles are sited within the direct
/// fire of the position that covers them, across the enemy's approach, to hold him in the
/// engagement area).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefenceObstacleDoctrine {
    /// Obstacle kind (`obstacles.ron`, one with `build_s_per_100m`).
    pub kind: String,
    /// Distance in front of the battle position's centre (m).
    pub distance_m: Stat<f64>,
    /// Length across the facing (m).
    pub length_m: Stat<f64>,
    /// Built only while no enemy contact is closer to the position than this (m).
    pub quiet_m: Stat<f64>,
}

/// Clearing a built-up objective (TODO B37, F12; FM 3-06.11 (2002) ch. 4-5, ATP 3-06 (2022)):
/// the squads clear it block by block from the near edge to the far edge; tanks follow in column
/// one bound behind, a section overwatching each street intersection, and do not pass the
/// infantry; after consolidation, once quiet, the squads remount.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrbanDoctrine {
    /// An objective with at least this many buildings inside its radius is built-up.
    pub min_buildings: u32,
    /// Depth of one clearing bound (m).
    pub clear_bound_m: Stat<f64>,
    /// Time the squads take to clear a bound once in its buildings (s).
    pub clear_hold_s: Stat<f64>,
    /// A street intersection this close to a bound is where the tanks overwatch it from (m).
    pub intersection_snap_m: Stat<f64>,
    /// The squads remount once the objective has been quiet this long after consolidation (s).
    pub remount_quiet_s: Stat<f64>,
    /// Width of one clearing sector across the direction of attack (m; TODO I11). The objective
    /// is divided into sectors of about this width; each squad platoon clears one, then the next
    /// still open, and the attack consolidates once every sector is cleared. None: one lane
    /// down the centre.
    #[serde(default)]
    pub sector_width_m: Option<Stat<f64>>,
}

/// Course-of-action choice (TODO F1; DESIGN.md §9.1): the commander scores templated courses of
/// action (an HTN-style method library: attack = frontal with support by fire, envelopment left
/// or right, bypass; defend = forward slope, reverse slope, in depth) from its side's picture and
/// the terrain, takes the best, and re-plans when the picture changes. FM 3-90 (2023) ch. 2 and
/// ch. 6 (forms of manoeuvre, defence); FM 5-0 (2022) ch. 5 (COA development and comparison by
/// weighted criteria). Every weight is a utility per unit of its feature (features are fractions
/// or ratios near 0..1), so they can be tuned offline (`tanks-headless tune`, TODO N7).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoaDoctrine {
    /// Re-score the courses of action this often while the attack has not reached its assault
    /// position, or the defence has no enemy close (s).
    pub replan_s: Stat<f64>,
    /// ... and switch only to one better by this much (utility), so the plan does not dither.
    pub replan_margin: Stat<f64>,
    /// At most this many switches per task.
    pub max_replans: u32,
    /// An attack with at least this many platoons leaves one in support by fire (FM 3-90 ch. 3:
    /// the support-by-fire element fixes the enemy while the assault element manoeuvres).
    pub sbf_min_platoons: u32,
    /// The support-by-fire position lies this far short of the objective on the axis (m).
    pub sbf_distance_m: Stat<f64>,
    /// Envelopment: the assault comes in this far round from the axis (deg).
    pub envelop_angle_deg: Stat<f64>,
    /// Bypass: known enemy within this distance of the route is passed at this distance (m).
    pub bypass_clearance_m: Stat<f64>,
    /// Reverse slope: candidate positions up to this far behind the battle position (m).
    pub reverse_slope_max_m: Stat<f64>,
    /// In depth: the rear position this far behind the battle position when the task has no
    /// alternate (m).
    pub depth_m: Stat<f64>,
    /// Code words (from `code_words`) the commander sends to start the assault from the assault
    /// position, and to bring dismounted carriers up to consolidate (FM 6-0 execution matrix).
    pub assault_word: String,
    pub consolidate_word: String,
    pub attack: AttackWeights,
    pub defend: DefendWeights,
}

/// Utility weights for the attack methods. Features: `exposure` = share of the assault route the
/// presumed or known defenders see; `time` = extra route time over the frontal route, as a
/// fraction; `flank` = sine of the angle between the assault and the axis (1 = from the flank);
/// `threat` = known enemy positions near the route (per position, off the objective); `ratio` =
/// ln(own vehicles / known enemy), clamped to ±2.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttackWeights {
    /// Priors per method.
    pub frontal: Stat<f64>,
    pub envelop: Stat<f64>,
    pub bypass: Stat<f64>,
    pub exposure: Stat<f64>,
    pub time: Stat<f64>,
    pub flank: Stat<f64>,
    pub threat: Stat<f64>,
    /// Frontal only: superiority makes the direct way acceptable (FM 3-90-1 planning ratios).
    pub ratio: Stat<f64>,
}

/// Utility weights for the defence methods. Features: `far_view` = share of the far approach
/// (1.5-3 km out) seen from the position; `near_view` = share of the near approach (0.3-1 km);
/// `exposure` = far view times the enemy's long-range threat (his artillery bursts seen near the
/// side, or his superiority); `outnumbered` = max(0, -ratio); `obstacle_view` = share of the
/// side's own obstacles in front of the position that it sees (TODO D10).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefendWeights {
    pub forward: Stat<f64>,
    pub reverse_slope: Stat<f64>,
    pub in_depth: Stat<f64>,
    pub far_view: Stat<f64>,
    pub near_view: Stat<f64>,
    pub exposure: Stat<f64>,
    /// Reverse slope and in depth only.
    pub outnumbered: Stat<f64>,
    /// Obstacles are covered by observed fire (FM 90-7 (1994) ch. 1; ATP 3-90.8 (2014) ch. 1):
    /// a position that sees its own obstacles is worth more. `None` = not scored.
    #[serde(default)]
    pub obstacle_view: Option<Stat<f64>>,
}

impl CoaDoctrine {
    /// Every tunable weight by name (`tanks-headless tune`, TODO N7).
    pub fn weights_mut(&mut self) -> Vec<(&'static str, &mut Stat<f64>)> {
        let (a, d) = (&mut self.attack, &mut self.defend);
        let mut w = vec![
            ("attack.frontal", &mut a.frontal),
            ("attack.envelop", &mut a.envelop),
            ("attack.bypass", &mut a.bypass),
            ("attack.exposure", &mut a.exposure),
            ("attack.time", &mut a.time),
            ("attack.flank", &mut a.flank),
            ("attack.threat", &mut a.threat),
            ("attack.ratio", &mut a.ratio),
            ("defend.forward", &mut d.forward),
            ("defend.reverse_slope", &mut d.reverse_slope),
            ("defend.in_depth", &mut d.in_depth),
            ("defend.far_view", &mut d.far_view),
            ("defend.near_view", &mut d.near_view),
            ("defend.exposure", &mut d.exposure),
            ("defend.outnumbered", &mut d.outnumbered),
        ];
        if let Some(o) = d.obstacle_view.as_mut() {
            w.push(("defend.obstacle_view", o));
        }
        w
    }
}

/// When the commander AI sends platoons to resupply and immobilised vehicles to recovery (plan
/// M8C-LOGISTICS §4; FM 17-15 (1996) and ATP 3-20.15 (2025) on sustainment: resupply during a
/// lull, one platoon at a time while the others hold the position).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogisticsDoctrine {
    /// Resupply a platoon whose main-gun rounds are below this fraction of its full load.
    pub ammo_threshold: Stat<f64>,
    /// ... or whose emptiest vehicle has less than this fraction of its fuel.
    pub fuel_threshold: Stat<f64>,
    /// Only with no fresh contact this close to the platoon (or the immobilised vehicle) (m).
    pub clear_of_contact_m: Stat<f64>,
    /// Do not send the same platoon again for this long after a resupply order (s).
    pub retry_s: Stat<f64>,
}

/// Attack position / line of departure (FM 3-90 ch. 3; FM 100-2-1 ch. 5: the echeloned attack
/// deploys from an attack position so the platoons hit together instead of one by one).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssaultDoctrine {
    /// Distance from the objective at which platoons halt and close up before the assault (m).
    pub assault_position_m: Stat<f64>,
    /// A platoon counts as in position within this distance of its assault position (m).
    pub in_position_m: Stat<f64>,
    /// Go anyway this long after the first platoon is in position (s).
    pub sync_timeout_s: Stat<f64>,
}

/// When the commander AI displaces defenders and commits the reserve (ATP 3-20.15 ch. 5:
/// supplementary and alternate positions; FM 3-90: counterattack by the reserve).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefenceDoctrine {
    /// Displace to the next position when a fresh contact is this close to the current one (m).
    pub displace_contact_range_m: Stat<f64>,
    /// ... or when the task's platoons have lost this fraction of their vehicles.
    pub displace_losses: Stat<f64>,
    /// Minimum time on a position before displacing again (s).
    pub displace_hold_s: Stat<f64>,
    /// Commit the reserve when a fresh contact is within this distance of the objective (m).
    pub reserve_commit_range_m: Stat<f64>,
    /// ... or when the side has lost this fraction of its vehicles.
    pub reserve_commit_losses: Stat<f64>,
    /// A displaced task with a `counterattack` objective goes back when a fresh contact is within
    /// this distance of the objective's edge (m) ...
    pub counterattack_range_m: Stat<f64>,
    /// ... but not until this long after it was ordered to that position (s).
    pub counterattack_hold_s: Stat<f64>,
    /// Hide position this far behind the primary battle position (m; ATP 3-20.15 ch. 5): the
    /// platoons wait there turret-down and move up when the enemy closes. None = straight onto
    /// the position.
    #[serde(default)]
    pub hide_back_m: Option<Stat<f64>>,
    /// ... they move up when a fresh contact is this close to the battle position (m).
    #[serde(default)]
    pub hide_until_m: Option<Stat<f64>>,
}

/// When the commander AI calls its batteries (FM 6-20-30 / ATP 3-09.42: fire support is
/// requested on targets that threaten the scheme of manoeuvre, never danger close).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FireSupportDoctrine {
    /// No call if any own vehicle is closer than this to the target (m).
    pub danger_close_m: Stat<f64>,
    /// Volleys per mission.
    pub volleys: u32,
    /// Minimum time between calls by a side (s).
    pub repeat_s: Stat<f64>,
    /// Only contacts reported within this many seconds are targeted.
    pub max_contact_age_s: Stat<f64>,
    /// Smoke volleys called on the nearest fresh contact when an attack deploys for the assault
    /// (ATP 3-09.42 / FM 3-90: obscure the enemy's observation of the assault force); 0 = never.
    #[serde(default)]
    pub smoke_volleys: u32,
    /// Adjust a mission once when its bursts, as seen, fall at least this far from the target
    /// (m; ATP 3-09.42 adjust fire: the observer sends a correction from the burst to the
    /// target). None = fire for effect only.
    #[serde(default)]
    pub adjust_min_m: Option<Stat<f64>>,
    /// Counterfire on enemy batteries the side's radars locate (TODO F13); None = never.
    #[serde(default)]
    pub counterfire: Option<CounterfireDoctrine>,
}

/// The commander's deliberate breach (TODO D10; FM 3-34.2 (2000) SOSRA, ATP 3-90.4 (2016)).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreachDoctrine {
    /// The support force waits hull-down this far short of the obstacle, overwatching the breach.
    pub overwatch_m: Stat<f64>,
    /// It follows through the lane after this long even if the breach force has not reported
    /// through (s).
    pub wait_timeout_s: Stat<f64>,
    /// Smoke is laid this far beyond the point of breach, between it and the defenders (m).
    pub screen_beyond_m: Stat<f64>,
    /// Smoke and suppression are called when the breach force is this close to the point of
    /// breach (m).
    pub fires_at_m: Stat<f64>,
}

/// Reactive counterfire (ATP 3-09.12 (2021) ch. 1 and FM 3-09 (2020) ch. 3: counterfire on
/// located firing batteries is a standing priority, behind fires that protect the force in
/// contact).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CounterfireDoctrine {
    /// A fresh contact closer than this to own forces is fired on before a located battery (m).
    pub close_threat_m: Stat<f64>,
    /// Volleys per counterfire mission.
    pub volleys: u32,
}

impl DoctrinePack {
    pub fn formation(&self, f: Formation) -> &FormationDef {
        self.formations.iter().find(|d| d.formation == f).unwrap_or(&self.formations[0])
    }
}

/// Limited visibility for movement (TODO G6): darker than `light_below` (optical
/// effectiveness, 1 = daylight) or thinner than `visibility_below_m`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimitedVisibility {
    pub light_below: Stat<f64>,
    pub visibility_below_m: Stat<f64>,
    /// The default march speed then (m/s).
    pub speed_mps: Stat<f64>,
}
