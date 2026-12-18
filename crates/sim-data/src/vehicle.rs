use serde::{Deserialize, Serialize};

use crate::{ServiceDates, Stat};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleDef {
    pub id: String,
    /// Display name: the real designation (DESIGN.md §14 #43).
    pub name: String,
    /// The real design it mirrors (documentation only).
    pub mirrors: String,
    pub in_service: ServiceDates,
    /// Role class: ammunition selection and target priority use it.
    pub class: VehicleClass,
    pub dimensions: Dimensions,
    pub mobility: MobilityDef,
    pub gun: GunLimits,
    pub crew: u8,
    pub sensors: Vec<SensorDef>,
    pub fire_control: FireControlDef,
    pub armament: ArmamentDef,
    pub armour: ArmourDef,
    pub ammo_stowage: AmmoStowage,
    /// Self-screening smoke grenade launchers.
    #[serde(default)]
    pub smoke_launcher: Option<crate::SmokeLauncherDef>,
    /// Engine exhaust smoke.
    #[serde(default)]
    pub engine_smoke: Option<crate::EngineSmokeDef>,
    /// Coaxial machine gun (bursts at infantry, TODO B3).
    #[serde(default)]
    pub coax: Option<crate::SmallArmDef>,
    /// Troop compartment (IFVs).
    #[serde(default)]
    pub troops: Option<crate::TroopsDef>,
    /// What a supply truck carries (M8c tailgate resupply, `Support` class only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo: Option<CargoDef>,
    /// Tow gear of a recovery vehicle (M8c recovery, `Recovery` class only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<RecoveryDef>,
    /// Signature management (M9 T6): a multispectral camouflage system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camouflage: Option<CamouflageDef>,
    /// Air defence guns and missiles (plan AIR-SUPPORT §5, `AirDefence` class).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub air_defence: Option<crate::AirDefenceDef>,
}

/// What a vehicle is, as a crew would call it when recognising it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleClass {
    /// Main battle tank.
    Mbt,
    /// Infantry fighting vehicle (autocannon, often an ATGM).
    Ifv,
    /// Light reconnaissance vehicle.
    Recon,
    /// Unarmed supply vehicle (M8c): carries cargo, fights nothing, does not count as a fighting
    /// vehicle for victory.
    Support,
    /// Armoured recovery vehicle (M8c): tows immobilised vehicles to the collection point, fights
    /// nothing, does not count as a fighting vehicle for victory.
    Recovery,
    /// Armoured engineer vehicle (TODO D9): a bridge layer or a combat engineer vehicle, carrying
    /// its bridge or blade as a kit (`obstacles.ron`) and no weapons modelled.
    Engineer,
    /// Air defence vehicle (plan AIR-SUPPORT §5): guns or missiles against aircraft.
    AirDefence,
    /// Attack helicopter (plan AIR-SUPPORT §2.1): a side asset, not force for victory.
    Helicopter,
    /// Fixed-wing attack aircraft (plan AIR-SUPPORT §2.1): a side asset, on the map only for its passes.
    FixedWing,
}

/// Tow gear of a recovery vehicle (plan M8C-RECOVERY §3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoveryDef {
    /// Towing speed with a vehicle of up to `rated_tow_kg` on the tow bar (m/s).
    pub tow_speed_mps: Stat<f64>,
    /// Heaviest vehicle it tows at `tow_speed_mps`; heavier ones go slower, in proportion.
    pub rated_tow_kg: Stat<f64>,
    /// Halted at the vehicle, rigging the tow bar (s).
    pub hookup_s: Stat<f64>,
    /// Halted at the collection point, dropping the tow (s).
    pub unhook_s: Stat<f64>,
}

impl RecoveryDef {
    /// Tow speed for a vehicle of `mass_kg` (m/s).
    pub fn tow_speed(&self, mass_kg: f64) -> f64 {
        self.tow_speed_mps.get() * (self.rated_tow_kg.get() / mass_kg.max(1.0)).min(1.0)
    }
}

/// Cargo capacity of a supply truck (plan M8C-TAILGATE-TRUCKS §3). Rounds are counted per stow
/// class: a scenario fills them with the rounds its side's vehicles carry unless it lists the
/// cargo itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CargoDef {
    /// Rated payload; the round counts below are derived from it (see the data notes).
    pub payload_kg: Stat<f64>,
    pub fuel_l: Stat<f64>,
    #[serde(default)]
    pub main_gun_rounds: u32,
    #[serde(default)]
    pub autocannon_rounds: u32,
    #[serde(default)]
    pub missiles: u32,
    #[serde(default)]
    pub smoke_salvos: u32,
}

/// What a round is meant for: a vehicle class or dismounted infantry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetClass {
    Mbt,
    Ifv,
    Recon,
    Infantry,
    Support,
    Recovery,
    /// Helicopters (and aircraft generally) as targets of ground weapons (plan AIR-SUPPORT §2.4).
    Aircraft,
}

impl From<VehicleClass> for TargetClass {
    fn from(c: VehicleClass) -> Self {
        match c {
            VehicleClass::Mbt => TargetClass::Mbt,
            VehicleClass::Ifv => TargetClass::Ifv,
            VehicleClass::Recon => TargetClass::Recon,
            VehicleClass::Support => TargetClass::Support,
            // Armoured hulls with no weapons, as the recovery vehicles.
            VehicleClass::Recovery | VehicleClass::Engineer => TargetClass::Recovery,
            // Light armour: rounds are chosen as against an IFV.
            VehicleClass::AirDefence => TargetClass::Ifv,
            VehicleClass::Helicopter | VehicleClass::FixedWing => TargetClass::Aircraft,
        }
    }
}

impl VehicleClass {
    pub fn label(self) -> &'static str {
        match self {
            VehicleClass::Mbt => "TANK",
            VehicleClass::Ifv => "IFV",
            VehicleClass::Recon => "RECON",
            VehicleClass::Support => "SUPPORT",
            VehicleClass::Recovery => "RECOVERY",
            VehicleClass::Engineer => "ENGINEER",
            VehicleClass::AirDefence => "AIR DEFENCE",
            VehicleClass::Helicopter => "HELICOPTER",
            VehicleClass::FixedWing => "AIRCRAFT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorKind {
    /// Direct-view optics and eyes: degrade with light level.
    Optical,
    /// Active IR / image intensifier: night channel, light-independent but short-ranged.
    NightChannel,
    /// Thermal imager: independent of light.
    Thermal,
}

/// A sight or viewer. Era is data: each subsystem carries its own in-service dates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorDef {
    pub name: String,
    pub kind: SensorKind,
    /// Resolvable cycles per milliradian at the working magnification (Johnson-criteria input).
    pub cycles_per_mrad: Stat<f64>,
    pub in_service: ServiceDates,
    /// Hard range limit (e.g. an active-IR illuminator's reach) (m).
    #[serde(default)]
    pub max_range_m: Option<Stat<f64>>,
    /// Field of view the sight searches with (deg; B24 D2). A sight narrower than the search
    /// sector finds a target outside its view only as fast as it sweeps the sector. None = a wide
    /// view (eyes, periscopes) that covers the sector.
    #[serde(default)]
    pub field_of_view_deg: Option<Stat<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FireControlDef {
    pub laser_rangefinder: bool,
    /// 1σ range error with the laser (m).
    pub laser_range_error_m: Stat<f64>,
    /// 1σ range error as a fraction of range without the laser (stadiametric estimate).
    pub estimated_range_error_fraction: Stat<f64>,
    /// 1σ residual ballistic error (charge temperature, wear, computer) (mrad).
    pub ballistic_error_mrad: Stat<f64>,
    /// 1σ aim/tracking error when stationary (mrad).
    pub aim_error_mrad: Stat<f64>,
    /// 1σ stabilisation error when firing on the move (mrad).
    pub moving_error_mrad: Stat<f64>,
    /// Residual lead error as a fraction of the lead angle (mrad scale).
    pub lead_error_fraction: Stat<f64>,
    /// Mean time to lay the gun on a new target after traverse (s).
    pub lay_time_s: Stat<f64>,
    pub lase_time_s: Stat<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmmoLoad {
    pub ammo: String,
    pub count: u32,
    /// Stand-off round (plan M8B-AT-TEAMS §5, B6): beyond this range the crew fires it first at a
    /// target it defeats; inside it, only when no other round does (m).
    #[serde(default)]
    pub prefer_beyond_m: Option<Stat<f64>>,
    /// Years this stowage entry applies (N11): a vehicle whose round changes mid-service lists one
    /// entry per period, so the overlap years do not carry both. None = whenever the round is in
    /// service.
    #[serde(default)]
    pub in_service: Option<ServiceDates>,
}

impl AmmoLoad {
    /// This entry is stowed in `year` (its own dates only; the round's dates are checked apart).
    pub fn stowed_in(&self, year: i32) -> bool {
        self.in_service.is_none_or(|d| d.contains(year))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArmamentDef {
    pub gun: String,
    pub load: Vec<AmmoLoad>,
    pub autoloader: bool,
    /// Time between rounds once the gun is laid (s).
    pub reload_s: Stat<f64>,
    pub turret_traverse_rad_s: Stat<f64>,
    /// The gun is fixed in the hull (TODO NAT12: Strv 103): laid in traverse by turning the
    /// whole vehicle, so it fires only along the hull; a halted crew turns the hull onto its
    /// target. `turret_traverse_rad_s` is then the hull's turn rate in laying.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hull_laid: bool,
    /// Maximum range the crew will engage at (m).
    pub max_engagement_range_m: Stat<f64>,
    /// Range out to which the crew engages vehicles (m; TODO D13c); none = as any target. A
    /// demolition gun (0) fires at troops and the buildings they hold, never at vehicles.
    #[serde(default)]
    pub vehicle_range_m: Option<Stat<f64>>,
}

/// Line-of-sight RHA equivalence against KE at normal attack on each face (mm).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArmourDef {
    /// Multiplier from the KE values below to RHA equivalence against shaped charges
    /// (composite and special armour defeat jets better than rods).
    pub ce_factor: Stat<f64>,
    /// Explosive reactive armour fitted to the front and sides (and the roof where it says so).
    #[serde(default)]
    pub era: Option<EraDef>,
    /// Active protection (M9 T1): hard-kill launchers or a soft-kill jammer and smoke system.
    #[serde(default)]
    pub aps: Option<ApsDef>,
    /// Roof screen against top attack (M9 T2: slat or mesh "cope cage" over the turret).
    #[serde(default)]
    pub roof_screen: Option<RoofScreenDef>,
    pub turret_front: Stat<f64>,
    pub turret_side: Stat<f64>,
    pub turret_rear: Stat<f64>,
    pub hull_front: Stat<f64>,
    pub hull_side: Stat<f64>,
    pub hull_rear: Stat<f64>,
    /// Turret roof and engine deck, met by plunging fire from above and by top-attack missiles
    /// (plan M8B-AT-TEAMS §3). Plain steel: `ce_factor` does not apply.
    pub top: Stat<f64>,
}

/// Explosive reactive armour: a finite number of tiles on the front and sides, and on some
/// vehicles the roof. A hit on a covered spot fires the tile, which disrupts a jet (and slightly
/// a rod) and is then spent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EraDef {
    pub in_service: ServiceDates,
    /// Tiles carried; each spent by one hit.
    pub tiles: u32,
    /// Probability that a hit on the front or a side strikes a tile (rear is not covered).
    pub coverage: Stat<f64>,
    /// Probability that a hit on the turret roof or engine deck (plunging fire, top attack)
    /// strikes a tile (B29: Kontakt-1 roof bricks, Kontakt-5 roof plates); None = the roof is
    /// bare.
    #[serde(default)]
    pub top_coverage: Option<Stat<f64>>,
    /// Fraction of shaped-charge penetration removed when a tile fires.
    pub ce_defeat: Stat<f64>,
    /// RHA equivalence added against kinetic rounds when a tile fires (mm).
    pub ke_gain_mm: Stat<f64>,
}

/// Active protection system (M9 T1, Tier 3: `estimate` with a speculative note where no public
/// figure exists).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApsDef {
    pub name: String,
    pub in_service: ServiceDates,
    pub kind: ApsKind,
    /// Interceptions before the launchers are empty (hard kill; ignored for soft kill).
    #[serde(default)]
    pub charges: u32,
    /// Chance an incoming threat of each class is defeated while the system can act.
    pub vs_missile: Stat<f64>,
    pub vs_rocket: Stat<f64>,
    pub vs_heat_round: Stat<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApsKind {
    /// Launches a countermeasure that destroys or deflects the round (Trophy, Arena class).
    HardKill,
    /// Jams the missile's guidance and screens with aerosol (Shtora class): command-guided
    /// missiles only.
    SoftKill,
}

/// Multispectral camouflage (M9 T6): factors on the optical contrast and the thermal contrast an
/// observer sees (1 = none).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CamouflageDef {
    pub name: String,
    pub in_service: ServiceDates,
    pub optical: Stat<f64>,
    pub thermal: Stat<f64>,
}

/// A screen over the turret roof that detonates top-attack warheads early (M9 T2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoofScreenDef {
    pub name: String,
    pub in_service: ServiceDates,
    /// Chance a top-attack warhead is set off on the screen, its jet spent before the roof.
    pub defeat: Stat<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmmoStowage {
    /// Main-gun rounds behind blow-out panels / isolated compartments.
    Isolated,
    /// Rounds in an unprotected carousel/hull: high cook-off risk.
    Exposed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmmoKind {
    /// Long-rod sabot (Lanz–Odermatt penetration).
    Apfsds,
    /// Armour-piercing discarding sabot from an autocannon: flat penetration scaled by v².
    Apds,
    /// Shaped charge (HEAT, also guided missiles): flat penetration, fights CE armour and ERA.
    Heat,
    /// High-explosive fragmentation: defeats only light armour, otherwise a non-penetrating hit.
    HeFrag,
    /// Smoke shell: no effect on target, makes clouds.
    Smoke,
}

impl AmmoKind {
    pub const ALL: [AmmoKind; 5] =
        [AmmoKind::Apfsds, AmmoKind::Apds, AmmoKind::Heat, AmmoKind::HeFrag, AmmoKind::Smoke];

    /// Shaped-charge rounds meet the chemical-energy armour values.
    pub fn is_chemical(self) -> bool {
        matches!(self, AmmoKind::Heat | AmmoKind::HeFrag)
    }

    pub fn label(self) -> &'static str {
        match self {
            AmmoKind::Apfsds => "APFSDS",
            AmmoKind::Apds => "APDS",
            AmmoKind::Heat => "HEAT",
            AmmoKind::HeFrag => "HE-FRAG",
            AmmoKind::Smoke => "SMOKE",
        }
    }
}

/// What a smoke shell makes where it lands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmmoSmoke {
    /// Id in `data/combat/smoke.ron`.
    pub kind: String,
    /// Clouds per round (a shell makes one; a base-ejection round a few).
    pub clouds: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmmoDef {
    pub id: String,
    pub name: String,
    pub mirrors: String,
    pub kind: AmmoKind,
    pub in_service: ServiceDates,
    pub muzzle_velocity_mps: Stat<f64>,
    /// Velocity lost per km of flight (m/s per km); APFSDS loses tens of m/s per km.
    pub velocity_loss_mps_per_km: Stat<f64>,
    /// Long-rod geometry (APFSDS only).
    #[serde(default)]
    pub rod_length_mm: Option<Stat<f64>>,
    #[serde(default)]
    pub rod_diameter_mm: Option<Stat<f64>>,
    #[serde(default)]
    pub rod_density_g_cm3: Option<Stat<f64>>,
    /// RHA penetration at the muzzle for APDS / HEAT / HE-FRAG (mm).
    #[serde(default)]
    pub flat_penetration_mm: Option<Stat<f64>>,
    /// Time to ready the next round after firing this one, where it differs from the
    /// weapon's reload (guided missiles, heavy rounds) (s).
    #[serde(default)]
    pub reload_s: Option<Stat<f64>>,
    /// Longest range this round is fired at (m); None = the weapon's limit.
    #[serde(default)]
    pub max_range_m: Option<Stat<f64>>,
    /// Target classes the crew picks this round for, in the AI's first choice.
    #[serde(default)]
    pub preferred_vs: Vec<TargetClass>,
    /// Radius within which the burst incapacitates men standing in the open (HE and
    /// multipurpose rounds; plan M8B-INFANTRY §4).
    #[serde(default)]
    pub lethal_radius_m: Option<Stat<f64>>,
    /// Explosive filler (kg): what the burst does to a building (TODO D4). None: scaled from the
    /// artillery shell by the lethal radius.
    #[serde(default)]
    pub charge_kg: Option<Stat<f64>>,
    /// Command-guided round (ATGM): flies to the aim point the gunner keeps on the target, so
    /// there is no superelevation (ranging) error, no ballistic bias and no lead error; only the
    /// gunner's tracking error and the missile's own dispersion remain.
    #[serde(default)]
    pub guided: bool,
    /// How the round is stowed when resupplied; None = a missile if guided, else a main-gun
    /// round (autocannon rounds and gun-launched missiles say so in their data).
    #[serde(default)]
    pub stow: Option<crate::StowClass>,
    #[serde(default)]
    pub smoke: Option<AmmoSmoke>,
    /// Tandem shaped charge: the precursor fires a reactive tile, which is spent but does not
    /// disrupt the main jet (plan M8B-AT-TEAMS §2.4).
    #[serde(default)]
    pub tandem: bool,
    /// Share of a penetration's catastrophic, firepower and crew outcomes this round achieves
    /// (small warheads make a narrow path behind the armour; plan M8B-AT-TEAMS §2.3). Mobility
    /// outcomes keep their full value. None = 1.
    #[serde(default)]
    pub behind_armour: Option<Stat<f64>>,
    /// Guided round whose seeker flies it to the target after launch: the gunner does not need
    /// to keep tracking (plan M8B-AT-TEAMS §2.2).
    #[serde(default)]
    pub fire_and_forget: bool,
    /// Laser beam-riding missile: the gunner still guides it (operator in the loop), but it has
    /// no infrared tracker for a soft-kill jammer to blind (Shtora class; T8).
    #[serde(default)]
    pub beam_riding: bool,
    /// Top-attack missile: dives onto the roof at this angle below the horizontal (deg).
    #[serde(default)]
    pub top_attack_deg: Option<Stat<f64>>,
    /// Shortest range at which the round arms or is gathered into guidance (m): a rocket's
    /// minimum arming distance (B32), a missile's gathering range. Crews do not fire inside it,
    /// and a round that strikes inside it does not function.
    #[serde(default)]
    pub min_range_m: Option<Stat<f64>>,
    /// Round-to-round dispersion, 1σ (mrad).
    pub dispersion_mrad: Stat<f64>,
    /// Published/estimated penetration at 2 km into RHA at normal (mm). For APFSDS it anchors
    /// the long-rod model (TODO NAT19): the model's curve is scaled through it at 2 km.
    #[serde(default)]
    pub reference_penetration_2km_mm: Option<Stat<f64>>,
    /// How a jet delivers this store on an attack pass (plan AIR-SUPPORT §3.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<crate::AirDelivery>,
}

impl EraDef {
    /// Chance a hit on `top` (the roof) or else the front or a side strikes a tile; None where
    /// no tile can be struck.
    pub fn coverage_of(&self, top: bool) -> Option<f64> {
        if top { self.top_coverage.as_ref().map(|c| c.get()) } else { Some(self.coverage.get()) }
    }
}

impl AmmoDef {
    /// Behind-armour factor (see `behind_armour`).
    pub fn behind_armour_factor(&self) -> f64 {
        self.behind_armour.as_ref().map_or(1.0, |b| b.get())
    }

    /// Stow class for resupply (see `stow`).
    pub fn stow_class(&self) -> crate::StowClass {
        self.stow.unwrap_or(if self.guided { crate::StowClass::Missile } else { crate::StowClass::MainGun })
    }

    /// Rod length, diameter and density for long-rod rounds.
    pub fn rod(&self) -> Option<(f64, f64, f64)> {
        Some((
            self.rod_length_mm.as_ref()?.get(),
            self.rod_diameter_mm.as_ref()?.get(),
            self.rod_density_g_cm3.as_ref()?.get(),
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dimensions {
    /// Hull length (m).
    pub hull_length_m: Stat<f64>,
    pub width_m: Stat<f64>,
    pub height_m: Stat<f64>,
    /// Hull roof height above ground (m): what a hull-down position must hide.
    pub hull_height_m: Stat<f64>,
    /// Gunner's primary sight height above ground (m).
    pub sight_height_m: Stat<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobilityDef {
    pub combat_mass_kg: Stat<f64>,
    /// Gross engine power (W).
    pub engine_power_w: Stat<f64>,
    /// Engine-to-sprocket efficiency (0..1).
    pub drivetrain_efficiency: Stat<f64>,
    /// Governed maximum forward speed on a road (m/s).
    pub max_speed_road_mps: Stat<f64>,
    /// Sustained cross-country speed on good open ground (m/s): ride/suspension limit.
    pub max_speed_cross_country_mps: Stat<f64>,
    pub max_speed_reverse_mps: Stat<f64>,
    /// Maximum longitudinal gradient climbable (rise/run).
    pub max_slope: Stat<f64>,
    /// Maximum side slope (rise/run).
    pub max_side_slope: Stat<f64>,
    /// Unprepared fording depth (m).
    pub fording_depth_m: Stat<f64>,
    pub vertical_step_m: Stat<f64>,
    pub trench_width_m: Stat<f64>,
    pub track_ground_contact_m: Stat<f64>,
    pub track_width_m: Stat<f64>,
    /// Hull yaw rate at low speed / pivot (rad/s).
    pub max_yaw_rate_rad_s: Stat<f64>,
    /// Lateral acceleration limit in turns (m/s²).
    pub max_lateral_accel_mps2: Stat<f64>,
    /// Service braking deceleration (m/s²).
    pub braking_decel_mps2: Stat<f64>,
    pub fuel_capacity_l: Stat<f64>,
    pub fuel_idle_lph: Stat<f64>,
    /// Brake-specific fuel consumption at load (L/kWh).
    pub fuel_per_kwh_l: Stat<f64>,
    /// Wheeled running gear (N12): steered wheels instead of skid steering, tyres on the soil.
    /// None = tracked.
    #[serde(default)]
    pub wheeled: Option<WheeledDef>,
}

/// Wheeled running gear (N12, Wong, Theory of Ground Vehicles: steering of wheeled vehicles,
/// tyre-soil interaction).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WheeledDef {
    /// Smallest turning radius (m): the yaw rate is at most speed / radius.
    pub turning_radius_m: Stat<f64>,
    /// Effective yaw rate of a multi-point turn at a crawl (rad/s), when the bearing to the
    /// route is too far round for one sweep: backing and filling.
    pub manoeuvre_turn_rate_rad_s: Stat<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GunLimits {
    pub depression_rad: Stat<f64>,
    pub elevation_rad: Stat<f64>,
    /// Suspension that tilts the hull (TODO NAT12: K2, Type 10, Strv 103): adds to the
    /// depression and elevation the gun can reach, so the crew can use a reverse slope or
    /// a hull-down position the gun alone could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt_rad: Option<Stat<f64>>,
}

impl GunLimits {
    /// Depression available with the suspension's tilt (negative rad).
    pub fn depression_with_tilt(&self) -> f64 {
        self.depression_rad.get() - self.tilt_rad.as_ref().map_or(0.0, |t| t.get())
    }
}
