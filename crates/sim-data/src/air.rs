//! Air support (docs/plans/AIR-SUPPORT.md): manned attack aircraft and attack helicopters
//! (`data/aircraft/*.ron`), how aircraft weapons are delivered (`AmmoDef::delivery`), air defence
//! weapons on vehicles and missile teams, and the model constants (`data/combat/air.ron`).
//!
//! Scope rule (CLAUDE.md): every aircraft here has a crew; air defence is crewed vehicles and
//! crewed missile teams.

use serde::{Deserialize, Serialize};

use crate::{
    AmmoLoad, AmmoStowage, ArmamentDef, ArmourDef, Dimensions, FireControlDef, GunLimits, MobilityDef, Outcomes,
    SensorDef, ServiceDates, Stat, VehicleClass, VehicleDef,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AirKind {
    /// Fixed-wing attack aircraft: on the map only during its passes (plan §2.1).
    FixedWing,
    /// Attack helicopter: on the map for the whole sortie.
    Helicopter,
}

impl AirKind {
    pub fn label(self) -> &'static str {
        match self {
            AirKind::FixedWing => "FIXED WING",
            AirKind::Helicopter => "ROTARY WING",
        }
    }
}

/// A load the aircraft flies with (plan §3.4): stores and rounds, by period.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadPreset {
    /// ANTI-ARMOUR, GENERAL, ...
    pub name: String,
    pub in_service: ServiceDates,
    pub items: Vec<AmmoLoad>,
}

/// Sight on a mast above the rotor: the crew looks over a crest before showing the fuselage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MastSightDef {
    pub in_service: ServiceDates,
    /// Height of the sight above the airframe's lowest point (m).
    pub height_m: Stat<f64>,
}

/// Infrared decoy flares (plan §2.5).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlaresDef {
    pub in_service: ServiceDates,
    /// Factor on an infrared missile's kill chance while the aircraft dispenses flares.
    pub factor: Stat<f64>,
}

/// Flight performance and sortie timing (plan §2.2, §4.4). Kinematic: no aerodynamics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlightDef {
    /// Transit speed (m/s).
    pub cruise_mps: Stat<f64>,
    /// Speed on the attack run (jets) or in nap-of-the-earth flight (helicopters) (m/s).
    pub attack_mps: Stat<f64>,
    /// Terrain-flight clearance above ground or treetops (m).
    pub clearance_m: Stat<f64>,
    /// Vertical speed limit (m/s).
    pub climb_mps: Stat<f64>,
    /// Turn rate limit (rad/s).
    pub turn_rate_rad_s: Stat<f64>,
    /// Time over the battle per sortie (s): playtime for jets, time on station for helicopters.
    pub playtime_s: Stat<f64>,
    /// Time from leaving the battle to being on call again: transit, rearm, refuel (s).
    pub turnaround_s: Stat<f64>,
    /// Response from on call (ground alert) to the initial point or the release point (s).
    pub response_s: Stat<f64>,
    /// Helicopters: hover height behind a mask, and the height to unmask to (m above ground).
    #[serde(default)]
    pub masked_hover_m: Option<Stat<f64>>,
    #[serde(default)]
    pub unmask_m: Option<Stat<f64>>,
    /// Jets: distance from the target of the initial point on the run-in (m).
    #[serde(default)]
    pub ip_m: Option<Stat<f64>>,
    /// Jets: distance from the target where the aircraft pops up from low level (m).
    #[serde(default)]
    pub popup_m: Option<Stat<f64>>,
    /// Jets: height at the top of the pop-up (m above ground).
    #[serde(default)]
    pub apex_m: Option<Stat<f64>>,
    /// Jets: most attack passes per sortie.
    #[serde(default)]
    pub passes: u32,
}

/// An attack aircraft or attack helicopter type (`data/aircraft/<id>.ron`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AircraftDef {
    pub id: String,
    /// Display name: the real designation.
    pub name: String,
    pub mirrors: String,
    pub in_service: ServiceDates,
    pub kind: AirKind,
    pub length_m: Stat<f64>,
    /// Wingspan or rotor diameter (m).
    pub span_m: Stat<f64>,
    pub height_m: Stat<f64>,
    /// Width of the fuselage seen head-on (m): the target a gunner aims at.
    pub fuselage_width_m: Stat<f64>,
    /// Crew's sight above the airframe's lowest point (m).
    pub sight_height_m: Stat<f64>,
    #[serde(default)]
    pub mast_sight: Option<MastSightDef>,
    pub crew: u8,
    pub sensors: Vec<SensorDef>,
    pub fire_control: FireControlDef,
    /// Gun traverse, reload between shots and the longest range the crew engages at.
    pub gun: String,
    pub reload_s: Stat<f64>,
    pub turret_traverse_rad_s: Stat<f64>,
    pub max_engagement_range_m: Stat<f64>,
    pub loads: Vec<LoadPreset>,
    /// RHA-equivalent protection of the crew and vital parts (mm): a hit that does not beat it is
    /// a protected hit (plan §2.4).
    pub protection_mm: Stat<f64>,
    pub flight: FlightDef,
    #[serde(default)]
    pub flares: Option<FlaresDef>,
}

impl AircraftDef {
    /// The load named `name`, or the first in service in `year`.
    pub fn load_for(&self, name: Option<&str>, year: i32) -> Option<&LoadPreset> {
        match name {
            Some(n) => self.loads.iter().find(|l| l.name == n && l.in_service.contains(year)),
            None => self.loads.iter().find(|l| l.in_service.contains(year)),
        }
    }

    /// Mast sight in service in `year`, if fitted.
    pub fn mast_in(&self, year: i32) -> Option<f64> {
        self.mast_sight.as_ref().filter(|m| m.in_service.contains(year)).map(|m| m.height_m.get())
    }

    pub fn flares_in(&self, year: i32) -> Option<f64> {
        self.flares.as_ref().filter(|f| f.in_service.contains(year)).map(|f| f.factor.get())
    }

    /// The target and shooter definition the sim uses for this aircraft (plan §2.1, decision
    /// #1): sensors, gunnery and damage then need no second code path. Ground mobility is unused.
    pub fn to_vehicle(&self, load: &LoadPreset) -> VehicleDef {
        let na = |v: f64| Stat {
            value: v,
            source: "not used for an aircraft".into(),
            confidence: crate::Confidence::Estimate,
            notes: None,
        };
        let prot = self.protection_mm.clone();
        VehicleDef {
            id: format!("{}~{}", self.id, load.name.to_lowercase().replace(' ', "-")),
            name: self.name.clone(),
            mirrors: self.mirrors.clone(),
            in_service: self.in_service,
            class: match self.kind {
                AirKind::FixedWing => VehicleClass::FixedWing,
                AirKind::Helicopter => VehicleClass::Helicopter,
            },
            dimensions: Dimensions {
                hull_length_m: self.length_m.clone(),
                width_m: self.fuselage_width_m.clone(),
                height_m: self.height_m.clone(),
                hull_height_m: Stat { value: self.height_m.get() * 0.6, ..self.height_m.clone() },
                sight_height_m: self.sight_height_m.clone(),
            },
            mobility: MobilityDef {
                combat_mass_kg: na(1.0),
                engine_power_w: na(0.0),
                drivetrain_efficiency: na(1.0),
                max_speed_road_mps: self.flight.cruise_mps.clone(),
                max_speed_cross_country_mps: self.flight.cruise_mps.clone(),
                max_speed_reverse_mps: na(0.0),
                max_slope: na(0.0),
                max_side_slope: na(0.0),
                fording_depth_m: na(0.0),
                vertical_step_m: na(0.0),
                trench_width_m: na(0.0),
                track_ground_contact_m: na(1.0),
                track_width_m: na(1.0),
                max_yaw_rate_rad_s: self.flight.turn_rate_rad_s.clone(),
                max_lateral_accel_mps2: na(0.0),
                braking_decel_mps2: na(0.0),
                fuel_capacity_l: na(0.0),
                fuel_idle_lph: na(0.0),
                fuel_per_kwh_l: na(0.0),
                wheeled: None,
            },
            gun: GunLimits { depression_rad: na(1.2), elevation_rad: na(0.3), tilt_rad: None },
            crew: self.crew,
            sensors: self.sensors.clone(),
            fire_control: self.fire_control.clone(),
            armament: ArmamentDef {
                hull_laid: false,
                gun: self.gun.clone(),
                load: load.items.clone(),
                autoloader: true,
                reload_s: self.reload_s.clone(),
                turret_traverse_rad_s: self.turret_traverse_rad_s.clone(),
                max_engagement_range_m: self.max_engagement_range_m.clone(),
                vehicle_range_m: None,
            },
            armour: ArmourDef {
                ce_factor: na(1.0),
                era: None,
                aps: None,
                roof_screen: None,
                turret_front: prot.clone(),
                turret_side: prot.clone(),
                turret_rear: prot.clone(),
                hull_front: prot.clone(),
                hull_side: prot.clone(),
                hull_rear: prot.clone(),
                top: prot,
            },
            ammo_stowage: AmmoStowage::Isolated,
            smoke_launcher: None,
            engine_smoke: None,
            coax: None,
            troops: None,
            cargo: None,
            recovery: None,
            camouflage: None,
            air_defence: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryMode {
    /// A strafe: a burst along a short line through the aim point.
    Gun,
    /// A salvo of unguided rockets.
    Rockets,
    /// Unguided or laser-guided bombs.
    Bomb,
    /// An air-to-ground guided missile fired by a jet.
    Missile,
}

/// How a jet delivers a store on an attack pass (plan §3.4). Helicopter weapons fire through the
/// vehicle gunnery instead.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AirDelivery {
    pub mode: DeliveryMode,
    /// Dive angle at release (deg).
    pub dive_deg: Stat<f64>,
    /// Slant range at release (m).
    pub release_m: Stat<f64>,
    /// Rounds or stores released per aircraft per pass.
    pub per_pass: u32,
    /// Gun: length of a burst (s); rounds = rate x burst.
    #[serde(default)]
    pub burst_s: Option<Stat<f64>>,
    #[serde(default)]
    pub rate_rps: Option<Stat<f64>>,
    /// High-explosive filler (kg): burst radii scale from the artillery shell by the cube root
    /// of the charge (Hopkinson-Cranz scaling).
    #[serde(default)]
    pub charge_kg: Option<Stat<f64>>,
    /// Risk-estimate distance at 0.1 % probability of incapacitation (m): danger close inside it
    /// (ATP 3-09.32, plan §3.5).
    pub risk_m: Stat<f64>,
    /// Needs a laser spot on the target (laser-guided bombs).
    #[serde(default)]
    pub laser: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AirWeaponKind {
    Gun,
    Missile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AirGuidance {
    /// Infrared homing: fire and forget, decoyed by flares.
    Infrared,
    /// Radio command or beam riding: the gunner keeps the target in sight until impact.
    Command,
}

/// An air defence weapon on a vehicle or a missile team (plan §5).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AirWeaponDef {
    pub name: String,
    pub in_service: ServiceDates,
    pub kind: AirWeaponKind,
    pub min_range_m: Stat<f64>,
    pub max_range_m: Stat<f64>,
    /// Highest target it engages (m above ground).
    pub max_alt_m: Stat<f64>,
    /// Missiles ready to fire, or bursts carried.
    pub rounds: u32,
    /// Time between bursts or launches (s).
    pub interval_s: Stat<f64>,
    /// Gun: chance a burst scores a damaging hit on a jet at the minimum range, falling linearly
    /// to `hit_far` at the maximum range. Missile: chance one missile kills a non-manoeuvring
    /// target (before combat degradation and flares).
    pub hit_near: Stat<f64>,
    #[serde(default)]
    pub hit_far: Option<Stat<f64>>,
    /// Missile flight speed (m/s).
    #[serde(default)]
    pub speed_mps: Option<Stat<f64>>,
    #[serde(default)]
    pub guidance: Option<AirGuidance>,
    /// Penetration of a hit (mm RHA): against the aircraft's `protection_mm`.
    pub penetration_mm: Stat<f64>,
    /// Missile teams: time to make ready once halted (s).
    #[serde(default)]
    pub setup_s: Option<Stat<f64>>,
}

/// Search radar of an air defence vehicle: acquires aircraft above its minimum altitude inside
/// its range and line of sight without an optical search (plan §2.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdRadarDef {
    pub in_service: ServiceDates,
    pub range_m: Stat<f64>,
    pub min_alt_m: Stat<f64>,
}

/// Air defence block of a vehicle (`VehicleDef::air_defence`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AirDefenceDef {
    #[serde(default)]
    pub radar: Option<AdRadarDef>,
    /// Time from acquiring an aircraft to the first burst or launch (s).
    pub reaction_s: Stat<f64>,
    pub weapons: Vec<AirWeaponDef>,
}

/// Model constants (`data/combat/air.ron`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AirModel {
    /// HE filler of the artillery shell `fires.ron` effects describe (kg).
    pub reference_charge_kg: Stat<f64>,
    /// Outcome of a hit that does not beat the aircraft's protection, one that does, and an air
    /// defence missile hit: catastrophic = shot down; mobility, firepower or crew = damaged.
    pub protected_hit: Outcomes,
    pub unprotected_hit: Outcomes,
    pub missile_hit: Outcomes,
    /// Factor on air defence gun hit chances against a helicopter at a hover or slow flight.
    pub helicopter_gun_factor: Stat<f64>,
    /// Factor on manufacturer missile kill chances for combat conditions.
    pub combat_degradation: Stat<f64>,
    /// Optical contrast of an aircraft seen against the sky (detection).
    pub sky_contrast: Stat<f64>,
    /// Detection cue factor of a helicopter (rotor flicker and noise) and of a jet (noise, speed).
    pub rotor_cue: Stat<f64>,
    pub jet_cue: Stat<f64>,
    /// Aircrew attack only what they acquire within this distance of the briefed point (m).
    pub acquire_radius_m: Stat<f64>,
    /// An own smoke cloud within this distance of the target marks it (m).
    pub mark_radius_m: Stat<f64>,
    /// A smoke marking round is fired this long before the pass's coordination corridor opens (s).
    pub mark_margin_s: Stat<f64>,
    /// Time to pass a brief to aircraft already on station (s).
    pub brief_s: Stat<f64>,
    /// Interval between the aircraft of a pair on the run (s).
    pub trail_s: Stat<f64>,
    /// Time from the end of one attack pass to the start of the next (re-attack pattern) (s).
    pub reattack_s: Stat<f64>,
    /// Airspace coordination corridor: half width (m) and lead time before the pass (s).
    pub corridor_half_width_m: Stat<f64>,
    pub corridor_lead_s: Stat<f64>,
    /// Helicopter battle position: radius around the firing positions kept clear of artillery (m).
    pub bp_clear_radius_m: Stat<f64>,
    /// Helicopters: time to rise to the unmask height (s), longest time unmasked before shifting
    /// (s), shots from one firing position, spacing of firing positions (m).
    pub unmask_s: Stat<f64>,
    pub unmasked_max_s: Stat<f64>,
    pub shots_per_position: u32,
    pub position_spacing_m: Stat<f64>,
    /// Without a battle position, firing positions lie within this of the engagement area and
    /// must see it from the unmask height (m; TODO AS9): the sight's identification range.
    pub firing_range_m: Stat<f64>,
    /// Helicopters climb this far above wires to cross a power line (m), looking this far ahead
    /// (s at their speed) for wires; firing positions keep this clear of power lines (m) (AS7).
    pub wire_clearance_m: Stat<f64>,
    pub wire_lookahead_s: Stat<f64>,
    pub wire_standoff_m: Stat<f64>,
    /// React to air attack: a release within this of a platoon member, or a helicopter firing at
    /// it, is an air attack on the platoon (m); distance a platoon disperses off the attack line.
    pub air_attack_radius_m: Stat<f64>,
    pub disperse_m: Stat<f64>,
    /// Ground laser target designator with the side's terminal controller (the JTAC chain is
    /// abstracted into the request, decision #4): a LASER mark cues the aircrew and lets them drop
    /// laser-guided bombs. None = no laser marks.
    #[serde(default)]
    pub laser_designator: Option<LaserDesignatorDef>,
}

/// A ground laser target designator (plan AIR-SUPPORT §3.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaserDesignatorDef {
    pub name: String,
    pub in_service: ServiceDates,
    pub source: String,
    pub confidence: crate::Confidence,
    #[serde(default)]
    pub notes: Option<String>,
}

/// Commander AI use of air support (plan §8; `DoctrinePack::air_support`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AirSupportDoctrine {
    /// Least time between requests by the side (s).
    pub repeat_s: Stat<f64>,
    /// Only contacts reported within this many seconds are targeted.
    pub max_contact_age_s: Stat<f64>,
    /// Defence: request when a fresh contact is within this of a defended position (m).
    pub defence_trigger_m: Stat<f64>,
    /// Helicopter attack-by-fire engagement area radius around the target group (m).
    pub engagement_radius_m: Stat<f64>,
    /// The helicopter team is given a battle position (TODO AS9) this far from the target (m),
    /// behind the side's own defended position or the attack's support-by-fire position, so it
    /// overlooks the engagement area across ground the side holds. None: the aircrew choose their
    /// own firing positions.
    #[serde(default)]
    pub helo_standoff_m: Option<Stat<f64>>,
}

/// An air asset given to a side (`SideDef::air_support`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AirAssign {
    pub callsign: String,
    /// Aircraft type id (`data/aircraft`).
    pub aircraft: String,
    /// Aircraft in the flight or team.
    #[serde(default = "two")]
    pub count: u32,
    /// Sorties the asset flies in the battle.
    #[serde(default = "one")]
    pub sorties: u32,
    /// Available from this time (s after the start); requests before it are refused.
    #[serde(default)]
    pub from_s: f64,
    /// Available until this time (s after the start); None = to the end.
    #[serde(default)]
    pub until_s: Option<f64>,
    /// Response time from on call; None = the type's.
    #[serde(default)]
    pub response_s: Option<f64>,
    /// Where it comes from and goes back to: a point on or beyond the map edge, or a FARP.
    pub base: [f64; 2],
    /// Load preset name; None = the first in service.
    #[serde(default)]
    pub load: Option<String>,
}

fn two() -> u32 {
    2
}

fn one() -> u32 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataSet;

    fn ds() -> DataSet {
        DataSet::load(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
    }

    #[test]
    fn aircraft_load_with_dated_loads_and_resolve_to_targets() {
        let ds = ds();
        for id in ["a10a", "a10c", "su25", "ah1f", "ah64a", "ah64d", "mi24v", "ka50", "ka52"] {
            let a = ds.aircraft(id).unwrap_or_else(|| panic!("{id}"));
            let year = a.in_service.from;
            let load = a.load_for(None, year).unwrap_or_else(|| panic!("{id}: a load in {year}"));
            let v = a.to_vehicle(load);
            assert!(matches!(v.class, VehicleClass::Helicopter | VehicleClass::FixedWing));
            assert!(v.armament.load.iter().all(|l| ds.ammo(&l.ammo).is_some()));
        }
        // The Longbow Hellfire comes with the Longbow (1998); the AH-64A carries the laser Hellfire.
        let d = ds.aircraft("ah64d").unwrap();
        assert!(d.load_for(Some("ANTI-ARMOUR"), 1999).unwrap().items.iter().any(|l| l.ammo == "atgm_hellfire_l"));
        assert!(d.mast_in(1999).is_some() && d.mast_in(1997).is_none());
        assert!(ds.aircraft("ah64a").unwrap().load_for(None, 1987).unwrap().items[0].ammo == "atgm_hellfire_a");
    }

    /// GAU-8: 80 % of rounds inside a 40 ft (12.2 m) circle at 4,000 ft (1,220 m) (Wikipedia,
    /// GAU-8 Avenger). For a circular normal error with sigma s the share inside radius R is
    /// 1 - exp(-R^2 / 2 s^2).
    #[test]
    fn gau8_dispersion_matches_the_published_80_percent_circle() {
        let a = ds().ammo("api_30_gau8").unwrap().clone();
        let s = a.dispersion_mrad.get() / 1000.0 * 1220.0;
        let share: f64 = 1.0 - (-(6.1f64 * 6.1) / (2.0 * s * s)).exp();
        assert!((share - 0.8).abs() < 0.03, "{share}");
    }

    #[test]
    fn air_defence_weapons_follow_the_year() {
        let ds = ds();
        let s = ds.vehicle("strela10").unwrap().air_defence.as_ref().unwrap();
        let in_year =
            |y: i32| s.weapons.iter().filter(|w| w.in_service.contains(y)).map(|w| w.name.as_str()).collect::<Vec<_>>();
        assert_eq!(in_year(1985), ["9M37"]);
        assert_eq!(in_year(1990), ["9M333"]);
        let team = ds.squad("manpads_r").unwrap();
        assert_eq!(team.anti_air.iter().filter(|w| w.in_service.contains(1987)).count(), 1);
        assert!(ds.squad("manpads_b").unwrap().anti_air.iter().all(|w| w.guidance == Some(AirGuidance::Infrared)));
        // Every jet store names its danger-close distance.
        for a in ds.ammo.iter().filter_map(|a| a.delivery.as_ref()) {
            assert!(a.risk_m.get() > 0.0);
        }
    }
}
