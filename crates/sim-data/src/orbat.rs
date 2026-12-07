//! Order of battle per doctrine pack (`data/doctrine/<pack>/orbat.ron`): the platoon templates
//! the quick-battle generator builds forces from (plan QB-QUICK-BATTLE-WORKSHOP §2.2). Which
//! vehicle fills a template is data too: the first of its preference list in service at the
//! side's year (era is data, CLAUDE.md rule 6).

use serde::{Deserialize, Serialize};

/// What a platoon template is for: the generator gives each role its commander task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatoonRole {
    Tank,
    Mech,
    Recon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatoonTemplate {
    pub id: String,
    pub name: String,
    pub role: PlatoonRole,
    /// Vehicles in the platoon.
    pub vehicles: u32,
    /// Vehicle ids, preferred first; the first in service at the side's year fills the platoon.
    pub prefer: Vec<String>,
    /// Squad ids carried (preferred first, first in service), one per carrier from vehicle 1,
    /// `squads` of them; 0 = none.
    #[serde(default)]
    pub squad_types: Vec<String>,
    #[serde(default)]
    pub squads: u32,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Orbat {
    /// Doctrine pack id this order of battle belongs to (set by the loader from the folder).
    #[serde(default)]
    pub pack: String,
    /// Side name in generated scenarios (`BLUE`, `RED`).
    pub side_name: String,
    /// Vehicle callsign from platoon and vehicle numbers: `{p}` and `{v}` are replaced
    /// (`{p}-{v}` gives `1-2`; `{p}{v}` gives `212`).
    pub vehicle_callsign: String,
    /// Number of the side's first platoon (1 for `1`, `2`, ...; 21 for `21`, `22`, ...).
    pub first_platoon: u32,
    pub templates: Vec<PlatoonTemplate>,
    /// Battery types for the side's fire support, preferred first.
    #[serde(default)]
    pub batteries: Vec<String>,
    /// Mine types for a defender's minefield, preferred first.
    #[serde(default)]
    pub mines: Vec<String>,
    /// Aircraft for generated air support, preferred first: the first helicopter and the first
    /// fixed-wing type in service at the side's year (plan AIR-SUPPORT §8).
    #[serde(default)]
    pub aircraft: Vec<String>,
    /// Organic air defence a side facing enemy aircraft takes (vehicle or squad ids, preferred
    /// first, the first in service).
    #[serde(default)]
    pub air_defence: Vec<String>,
    /// Weapon-locating radars for a generated battle (`data/combat/fires.ron`), preferred first:
    /// the first in service at the side's year (TODO F14).
    #[serde(default)]
    pub radars: Vec<String>,
    pub source: String,
}

impl Orbat {
    pub fn template(&self, id: &str) -> Option<&PlatoonTemplate> {
        self.templates.iter().find(|t| t.id == id)
    }

    /// The first template with this role.
    pub fn of_role(&self, role: PlatoonRole) -> Option<&PlatoonTemplate> {
        self.templates.iter().find(|t| t.role == role)
    }

    /// Callsign of vehicle `v` (1-based) of platoon `p`.
    pub fn callsign(&self, p: u32, v: u32) -> String {
        self.vehicle_callsign.replace("{p}", &p.to_string()).replace("{v}", &v.to_string())
    }
}
