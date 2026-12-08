//! Crew quality (TODO Q7; `data/combat/crew.ron`).

use serde::{Deserialize, Serialize};

use crate::Stat;

/// One crew level: multipliers on the vehicle data (which assumes a trained crew).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrewLevel {
    pub id: String,
    pub name: String,
    /// Laying time of the gunner.
    pub lay_time: Stat<f64>,
    /// Aiming errors (halted and on the move).
    pub aim_error: Stat<f64>,
    /// Cycles the crew's sights resolve (search, recognition, identification).
    pub sight_cycles: Stat<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrewModel {
    pub levels: Vec<CrewLevel>,
}

impl CrewModel {
    pub fn level(&self, id: &str) -> Option<&CrewLevel> {
        self.levels.iter().find(|l| l.id == id)
    }
}

impl CrewLevel {
    /// The level changes nothing (the vehicle data as written).
    pub fn neutral(&self) -> bool {
        self.lay_time.get() == 1.0 && self.aim_error.get() == 1.0 && self.sight_cycles.get() == 1.0
    }
}
