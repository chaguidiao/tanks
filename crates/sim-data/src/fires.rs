//! Fire support (DESIGN.md §6.5, decision 21): batteries called by the player, their effects on
//! vehicles, and suppression. `data/combat/fires.ron`.

use serde::{Deserialize, Serialize};

use crate::{Outcomes, ServiceDates, Stat, VehicleClass};

/// A self-propelled battery type. A scenario places one (`BatteryAssign`) for a side.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryDef {
    pub id: String,
    pub name: String,
    /// The real design it mirrors (documentation only).
    pub mirrors: String,
    pub in_service: ServiceDates,
    /// Guns that fire together in one volley.
    pub tubes: u32,
    pub min_range_m: Stat<f64>,
    pub max_range_m: Stat<f64>,
    /// Time from the call for fire to "shot" (s).
    pub fdc_delay_s: Stat<f64>,
    /// Time between volleys of a fire-for-effect mission (s).
    pub volley_interval_s: Stat<f64>,
    /// Time of flight: `base + per_km · range` (s).
    pub tof_base_s: Stat<f64>,
    pub tof_per_km_s: Stat<f64>,
    /// 1σ range error as a fraction of range.
    pub range_error_frac: Stat<f64>,
    /// 1σ deflection error (mrad).
    pub deflection_error_mrad: Stat<f64>,
    /// 1σ systematic range error of unregistered fire (survey, met and gun calibration), as a
    /// fraction of range. Drawn once per battery; only an observer's correction removes it.
    pub range_bias_frac: Stat<f64>,
    /// 1σ systematic deflection error (mrad).
    pub deflection_bias_mrad: Stat<f64>,
    /// Time from an observer's correction to the next volley (s): shorter than a new call.
    pub adjust_delay_s: Stat<f64>,
    pub he_rounds: u32,
    /// Explosive filling of the battery's HE round (kg; TODO NAT18). The HE effects describe the
    /// reference shell (`air.ron` `reference_charge_kg`, 155 mm); a burst's radii scale by the cube
    /// root of the charge against it (Hopkinson-Cranz, as bombs and rockets). Absent = the
    /// reference shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_charge_kg: Option<Stat<f64>>,
    pub smoke_rounds: u32,
    /// Smoke kind id in `smoke.ron` for a smoke round.
    pub smoke_kind: String,
    /// Restocking from the trains (M8c C3); absent = the battery never restocks by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resupply: Option<BatteryResupply>,
    /// Survivability moves (M8c C3); absent = the battery never displaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displace: Option<BatteryDisplace>,
    /// Scatterable anti-tank mines (TODO D9); absent = the battery fires none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mines: Option<ScatterableMines>,
}

/// Artillery-delivered anti-tank mines (TODO D9; FM 20-32 (1998) ch. 7, scatterable mines): a
/// mission lays a minefield across the line of fire, centred on the aim point.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScatterableMines {
    pub name: String,
    pub in_service: ServiceDates,
    /// Mine type (`obstacles.ron` mines).
    pub mine: String,
    /// Rounds held by the battery.
    pub rounds: u32,
    pub mines_per_round: Stat<f64>,
    /// Front (along the line laid) and depth of the field one mission lays (m).
    pub front_m: Stat<f64>,
    pub depth_m: Stat<f64>,
}

/// The battery's ammunition vehicles fetch rounds from the trains when the stock runs low
/// (ATP 3-09.50 ch. 4, battery ammunition resupply). The guns keep firing what is left.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryResupply {
    /// A resupply starts when HE drops below this fraction of the basic load and the battery is
    /// not firing.
    pub threshold_frac: Stat<f64>,
    /// Time from the start of a resupply until the basic load is back (s).
    pub resupply_s: Stat<f64>,
    /// Basic loads held in the trains for the battery; a scenario may override it.
    pub loads: u32,
}

/// After a number of missions the battery moves to a new position to survive counter-battery
/// fire (ATP 3-09.50 ch. 2, survivability moves); it cannot fire while moving and laying.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryDisplace {
    /// Missions fired from one position before it displaces.
    pub after_missions: u32,
    /// Time out of action: march order, move, emplace and lay (s).
    pub displace_s: Stat<f64>,
    /// Distance moved to the new position (m); None = it lays again where it was.
    #[serde(default)]
    pub move_m: Option<Stat<f64>>,
}

/// Effect of one HE shell on one vehicle class.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClassEffect {
    pub class: VehicleClass,
    /// Within `direct_radius_m`: hit on the roof, tracks or running gear.
    pub direct: Outcomes,
    /// Within `near_radius_m`: blast and fragments.
    pub near: Outcomes,
    /// Chance that fragments damage the sights.
    pub near_sights: Stat<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeEffects {
    pub direct_radius_m: Stat<f64>,
    pub near_radius_m: Stat<f64>,
    /// Radius within which a shell incapacitates men standing in the open.
    pub personnel_lethal_radius_m: Stat<f64>,
    pub classes: Vec<ClassEffect>,
}

/// Suppression: a 0..1 state per vehicle that rises under fire and decays.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuppressionModel {
    /// A burst this close adds suppression, falling linearly to zero at the radius (m).
    pub burst_radius_m: Stat<f64>,
    /// Suppression added by a burst at the vehicle (0..1).
    pub burst_peak: Stat<f64>,
    pub decay_per_s: Stat<f64>,
    /// Added to the target of a direct-fire round that misses.
    pub near_miss: Stat<f64>,
    /// Added to the target of a round that hits but does not penetrate.
    pub glancing_hit: Stat<f64>,
    /// Detection cycles are multiplied by `1 - sensor_penalty · s` (crews buttoned up).
    pub sensor_penalty: Stat<f64>,
    /// Laying and reload times are multiplied by `1 + slow_gain · s`.
    pub slow_gain: Stat<f64>,
    /// Platoon drill "react to indirect fire": a burst within this distance of a member (m)...
    pub react_radius_m: Stat<f64>,
    /// ...in the last this many seconds triggers it.
    pub react_window_s: Stat<f64>,
    /// Minimum time between reports (s).
    pub react_cooldown_s: Stat<f64>,
    /// A vehicle's missile gunner loses a command-guided missile in flight above this
    /// suppression, and does not launch one while above it (B30, operator in the loop).
    pub guidance_lost_above: Stat<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FireSupportModel {
    pub batteries: Vec<BatteryDef>,
    pub effects: HeEffects,
    pub suppression: SuppressionModel,
    /// Furthest a burst is seen (flash, dust and smoke column) with a line of sight to it, in
    /// clear daylight (m; TODO E2). Cut to the visibility and by poor light.
    pub burst_seen_m: Stat<f64>,
    /// Weapon-locating radars (M8f2, TODO F13).
    #[serde(default)]
    pub radars: Vec<RadarDef>,
    /// What counter-battery fire does to a battery (TODO F13); None = batteries are not hit.
    #[serde(default)]
    pub battery_damage: Option<BatteryDamage>,
}

/// A weapon-locating radar (TODO F13): it tracks shells in flight inside its sector and
/// computes where they were fired from (FM 3-09.12 (2002) ch. 5, radar employment).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarDef {
    pub id: String,
    pub name: String,
    pub mirrors: String,
    pub in_service: ServiceDates,
    /// Furthest battery it locates (cannon artillery) (m).
    pub max_range_m: Stat<f64>,
    /// Width of its search sector (deg).
    pub sector_deg: Stat<f64>,
    /// Chance that one volley inside its coverage gives a location.
    pub locate_p: Stat<f64>,
    /// 1σ error of the located position, per km of range (m).
    pub error_m_per_km: Stat<f64>,
    /// Time from the volley to the location reaching the side (s).
    pub process_s: Stat<f64>,
}

/// Counter-battery effect on a battery position: an HE round inside `radius_m` of it destroys a
/// gun (with its crew) with chance `tube_kill_p`; a battery with no guns left is out of action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryDamage {
    pub radius_m: Stat<f64>,
    pub tube_kill_p: Stat<f64>,
}

impl FireSupportModel {
    pub fn battery(&self, id: &str) -> Option<&BatteryDef> {
        self.batteries.iter().find(|b| b.id == id)
    }

    pub fn radar(&self, id: &str) -> Option<&RadarDef> {
        self.radars.iter().find(|r| r.id == id)
    }

    pub fn class_effect(&self, class: VehicleClass) -> Option<&ClassEffect> {
        self.effects.classes.iter().find(|c| c.class == class)
    }
}
