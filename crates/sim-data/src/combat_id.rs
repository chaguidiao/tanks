//! Combat identification and own-position reporting (M8e2, TODO E5/E6).

use serde::{Deserialize, Serialize};

use crate::{ServiceDates, Stat};

/// A combat identification aid on own vehicles (markings, panels).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatIdAid {
    pub name: String,
    pub in_service: ServiceDates,
    /// Multiplier on the cycles needed to identify an own vehicle (below 1 = easier).
    pub identify_factor: Stat<f64>,
}

/// How a side's units report their positions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PositionReporting {
    pub id: String,
    pub name: String,
    pub in_service: ServiceDates,
    /// Seconds between a unit's position reports.
    pub interval_s: Stat<f64>,
    /// 1σ error of a reported position (m).
    pub error_m: Stat<f64>,
    /// A digital network: contacts are shared to every crew's display, so any crew can be cued
    /// onto a target another platoon reported (M9 T7, networked fire control).
    #[serde(default)]
    pub digital: bool,
}

/// `data/combat/combat_id.ron`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatIdModel {
    /// A crew takes a vehicle for a friend when it is this close to where its side's picture
    /// puts an own unit (plus that report's error) (m).
    pub friend_radius_m: Stat<f64>,
    /// A vehicle once taken for a friend is not searched again for this long while still seen (s).
    pub clear_s: Stat<f64>,
    /// How fast crews allow a friend to have moved since its last report (m/s): the friend
    /// radius grows by this times the report's age.
    pub drift_mps: Stat<f64>,
    pub aids: Vec<CombatIdAid>,
    pub reporting: Vec<PositionReporting>,
}

impl CombatIdModel {
    /// Identification factor of the aids in service in `year` (the best one).
    pub fn identify_factor(&self, year: i32) -> f64 {
        self.aids.iter().filter(|a| a.in_service.contains(year)).map(|a| a.identify_factor.get()).fold(1.0, f64::min)
    }

    /// The first reporting system of `prefer` in service in `year`.
    pub fn reporting_for(&self, prefer: &[String], year: i32) -> Option<&PositionReporting> {
        prefer.iter().filter_map(|id| self.reporting.iter().find(|r| r.id == *id)).find(|r| r.in_service.contains(year))
    }
}
