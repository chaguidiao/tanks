//! Resupply rates (docs/plans/M8C-LOGISTICS.md; `data/combat/logistics.ron`). A supply point
//! transfers fuel, rounds and smoke salvos to the vehicles it serves at these rates, so
//! resupply costs time; the scenario places the points and their stocks.

use serde::{Deserialize, Serialize};

use crate::Stat;

/// How a round is stowed during resupply, which sets its transfer rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StowClass {
    /// Main-gun rounds, handed in and racked one by one (gun-launched missiles too).
    MainGun,
    /// Autocannon rounds, loaded as linked belts.
    Autocannon,
    /// Missiles for an external or turret launcher.
    Missile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogisticsModel {
    pub main_gun_rounds_per_min: Stat<f64>,
    pub autocannon_rounds_per_min: Stat<f64>,
    pub missiles_per_min: Stat<f64>,
    pub smoke_salvos_per_min: Stat<f64>,
    pub fuel_l_per_min: Stat<f64>,
    /// Vehicles a supply point serves at the same time (service-station method).
    pub stations: Stat<f64>,
    /// A vehicle within this distance of the point's centre can be served (m).
    pub point_radius_m: Stat<f64>,
    /// Tailgate resupply (plan M8C-TAILGATE-TRUCKS §3): the trucks gather this far behind the
    /// platoon before going forward (m).
    pub release_m: Stat<f64>,
    /// A serving truck parks this far behind the vehicle it serves (m).
    pub tailgate_m: Stat<f64>,
    /// A truck stops serving and withdraws when a burst lands this close or it is fired at (m).
    pub withdraw_burst_m: Stat<f64>,
    /// Recovery (plan M8C-RECOVERY §3): length of the tow bar, and where the recovery vehicle
    /// stops behind the vehicle it hooks up (m).
    pub hitch_m: Stat<f64>,
    /// Repair of a mobility kill at the collection point (s).
    pub repair_mobility_s: Stat<f64>,
    /// A supply truck sent to a supply point is reloaded from empty to a full load of its type
    /// in this time (s), as far as the point holds it (TODO C5). `None` = trucks are not
    /// reloaded.
    #[serde(default)]
    pub truck_reload_s: Option<Stat<f64>>,
    /// A firepower kill is repaired in this time once the vehicle stands at its recovery
    /// vehicles (the collection point) (s) (TODO C6). `None` = not repaired.
    #[serde(default)]
    pub repair_firepower_s: Option<Stat<f64>>,
    /// Share of the mobility kills recovered to the collection point that are beyond the
    /// unit's repair and are evacuated instead (TODO C6). `None` = every one is repaired.
    #[serde(default)]
    pub beyond_repair_share: Option<Stat<f64>>,
}

impl LogisticsModel {
    pub fn rounds_per_min(&self, class: StowClass) -> f64 {
        match class {
            StowClass::MainGun => self.main_gun_rounds_per_min.get(),
            StowClass::Autocannon => self.autocannon_rounds_per_min.get(),
            StowClass::Missile => self.missiles_per_min.get(),
        }
    }
}
