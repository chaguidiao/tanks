//! Radios and jammers (plan M8E-RECON-COMMS §3, TODO E3): dated classes, jamming by distance
//! and terrain masking, repeated transmissions.

use serde::{Deserialize, Serialize};

use crate::{ServiceDates, Stat};

/// A combat net radio class.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadioDef {
    pub id: String,
    pub name: String,
    pub mirrors: String,
    pub in_service: ServiceDates,
    pub frequency_hopping: bool,
    /// Multiplier on a jammer's effective radius against this radio (1 = single channel).
    pub jam_factor: Stat<f64>,
}

/// A ground jammer class.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JammerDef {
    pub id: String,
    pub name: String,
    pub mirrors: String,
    pub in_service: ServiceDates,
    /// Radius within which it can deny a single-channel VHF net (m).
    pub radius_m: Stat<f64>,
    /// Antenna mast height (m): terrain between the mast and a radio masks the jamming.
    pub mast_m: Stat<f64>,
    /// Multiplier on its radius against frequency-hopping radios (follower jammers do better).
    pub vs_hopping: Stat<f64>,
}

/// All radios, jammers and the shared rules (`data/combat/comms.ron`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommsModel {
    pub radios: Vec<RadioDef>,
    pub jammers: Vec<JammerDef>,
    /// Chance a transmission fails next to the jammer; it falls linearly to zero at the radius.
    pub max_fail: Stat<f64>,
    /// Delay before a failed transmission is repeated ("SAY AGAIN") (s).
    pub repeat_s: Stat<f64>,
    /// Repeats of a spot report before it is given up.
    pub report_repeats: u32,
    /// Failure chance from which a platoon reports jamming and counts as JAMMED.
    pub jammed_above: Stat<f64>,
}

impl CommsModel {
    pub fn radio(&self, id: &str) -> Option<&RadioDef> {
        self.radios.iter().find(|r| r.id == id)
    }

    pub fn jammer(&self, id: &str) -> Option<&JammerDef> {
        self.jammers.iter().find(|j| j.id == id)
    }

    /// The first radio of `prefer` (a doctrine pack's list) in service in `year`.
    pub fn radio_for(&self, prefer: &[String], year: i32) -> Option<&RadioDef> {
        prefer.iter().filter_map(|id| self.radio(id)).find(|r| r.in_service.contains(year))
    }
}
