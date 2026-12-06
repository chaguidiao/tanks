//! Vehicle configurations (plan QB-QUICK-BATTLE-WORKSHOP §3): a base vehicle, modules swapped
//! into its slots and an ammunition load, resolved into a plain [`VehicleDef`] before the sim
//! starts, so the simulation and its formulas never see a configuration.
//!
//! Modules (`data/modules/*.ron`) borrow their numbers from a donor vehicle file (the A1's gun,
//! the B's ERA), so no figure is copied and each keeps its source; a module adds its installed
//! mass, the vehicles it fits and its notes. `fits` lists the vehicles the sources show it on
//! (HISTORICAL); `what_if` adds plausible fits the data explains (WHAT-IF). Dates are never
//! widened: a configuration is in service only when its base and every module are, and an
//! anachronism is asked for with the side's tech year (DESIGN.md §14 #42).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{AmmoLoad, DataSet, ServiceDates, Stat, StowClass, VehicleDef};

/// Separator between the base vehicle id and the configuration name in a configured id.
pub const CONFIG_SEP: char = '~';

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    MainGun,
    Sights,
    FireControl,
    Armour,
    Era,
    Powerpack,
    /// Active protection (M9 T1).
    Aps,
    /// Roof screen against top attack (M9 T2).
    Screen,
    /// Multispectral camouflage (M9 T6).
    Camouflage,
}

impl Slot {
    /// Resolution order, and the order the workshop lists slots in.
    pub const ALL: [Slot; 9] = [
        Slot::MainGun,
        Slot::Sights,
        Slot::FireControl,
        Slot::Armour,
        Slot::Era,
        Slot::Powerpack,
        Slot::Aps,
        Slot::Screen,
        Slot::Camouflage,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Slot::MainGun => "MAIN GUN",
            Slot::Sights => "SIGHTS",
            Slot::FireControl => "FIRE CONTROL",
            Slot::Armour => "ARMOUR",
            Slot::Era => "ERA",
            Slot::Powerpack => "POWERPACK",
            Slot::Aps => "APS",
            Slot::Screen => "ROOF SCREEN",
            Slot::Camouflage => "CAMOUFLAGE",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleDef {
    pub id: String,
    pub name: String,
    pub slot: Slot,
    pub mirrors: String,
    pub in_service: ServiceDates,
    /// The vehicle whose block for this slot the module is; None = the slot empty (no ERA).
    #[serde(default)]
    pub donor: Option<String>,
    /// Vehicles that carry this module as built (their STOCK choice for the slot).
    pub stock: Vec<String>,
    /// Vehicles the sources show it fitted to, besides `stock`.
    #[serde(default)]
    pub fits: Vec<String>,
    /// Further vehicles it plausibly fits (WHAT-IF only); `what_if_note` says why.
    #[serde(default)]
    pub what_if: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what_if_note: Option<String>,
    /// Installed mass of the module (kg); only differences between modules in a slot matter.
    pub mass_kg: Stat<f64>,
    /// The system itself, for the APS slot (no donor: few vehicles in the data carry one).
    #[serde(default)]
    pub aps: Option<crate::ApsDef>,
    /// The screen itself, for the ROOF SCREEN slot.
    #[serde(default)]
    pub roof_screen: Option<crate::RoofScreenDef>,
    /// The system itself, for the CAMOUFLAGE slot.
    #[serde(default)]
    pub camouflage: Option<crate::CamouflageDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl ModuleDef {
    pub fn is_stock(&self, vehicle: &str) -> bool {
        self.stock.iter().any(|s| s == vehicle)
    }

    /// Fits `vehicle` historically (as built or as the sources show it fitted).
    pub fn fits_historically(&self, vehicle: &str) -> bool {
        self.is_stock(vehicle) || self.fits.iter().any(|s| s == vehicle)
    }

    pub fn fits(&self, vehicle: &str, what_if: bool) -> bool {
        self.fits_historically(vehicle) || (what_if && self.what_if.iter().any(|s| s == vehicle))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleConfig {
    /// Short name; the configured vehicle's id is `<base>~<name>`.
    pub name: String,
    pub base: String,
    /// Module ids; slots not listed keep the base vehicle's own block.
    #[serde(default)]
    pub modules: Vec<String>,
    /// Ammunition load (ammo id, rounds); empty = the stock load (of the gun's donor if the
    /// gun was swapped).
    #[serde(default)]
    pub load: Vec<(String, u32)>,
    /// Allow WHAT-IF fits.
    #[serde(default)]
    pub what_if: bool,
}

impl VehicleConfig {
    pub fn id(&self) -> String {
        format!("{}{CONFIG_SEP}{}", self.base, self.name)
    }

    /// A configuration of `base` with nothing changed.
    pub fn stock(base: &str, name: &str) -> Self {
        Self { name: name.into(), base: base.into(), modules: Vec::new(), load: Vec::new(), what_if: false }
    }
}

/// Rounds of each stow class (main gun, autocannon, missile) a load holds.
pub fn load_by_class(ds: &DataSet, load: &[(String, u32)]) -> [u32; 3] {
    let mut out = [0u32; 3];
    for (a, n) in load {
        if let Some(d) = ds.ammo(a) {
            out[class_index(d.stow_class())] += n;
        }
    }
    out
}

fn class_index(c: StowClass) -> usize {
    match c {
        StowClass::MainGun => 0,
        StowClass::Autocannon => 1,
        StowClass::Missile => 2,
    }
}

fn intersect(a: &ServiceDates, b: &ServiceDates) -> ServiceDates {
    let to = match (a.to, b.to) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    };
    ServiceDates { from: a.from.max(b.from), to }
}

impl DataSet {
    pub fn module(&self, id: &str) -> Option<&ModuleDef> {
        self.modules.iter().find(|m| m.id == id)
    }

    /// The module `vehicle` carries as built in `slot`, if the data records one.
    pub fn stock_module(&self, vehicle: &str, slot: Slot) -> Option<&ModuleDef> {
        self.modules.iter().find(|m| m.slot == slot && m.is_stock(vehicle))
    }

    /// Modules that fit `vehicle` in `slot` (its stock module first), or none when the data
    /// records no stock module there (the slot cannot be changed on this vehicle).
    pub fn modules_for(&self, vehicle: &str, slot: Slot, what_if: bool) -> Vec<&ModuleDef> {
        let Some(stock) = self.stock_module(vehicle, slot) else { return Vec::new() };
        let mut v = vec![stock];
        v.extend(self.modules.iter().filter(|m| m.slot == slot && m.id != stock.id && m.fits(vehicle, what_if)));
        v
    }

    /// Rounds the resolved vehicle's gun can be loaded with: every round any vehicle with the
    /// same main armament carries, except gun-launched missiles unless the vehicle's own stock
    /// fire control came with them (a missile needs its guidance set).
    pub fn compatible_rounds(&self, v: &VehicleDef, fire_control_from: &str) -> Vec<String> {
        let guidance = self.vehicle(fire_control_from).is_some_and(|d| {
            d.armament
                .load
                .iter()
                .any(|l| self.ammo(&l.ammo).is_some_and(|a| a.guided && a.stow_class() == StowClass::MainGun))
        });
        let mut out: Vec<String> = Vec::new();
        for d in self.vehicles.iter().filter(|d| d.armament.gun == v.armament.gun && !d.id.contains(CONFIG_SEP)) {
            for l in &d.armament.load {
                let Some(a) = self.ammo(&l.ammo) else { continue };
                if a.guided && a.stow_class() == StowClass::MainGun && !guidance {
                    continue;
                }
                if !out.contains(&a.id) {
                    out.push(a.id.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// Rack capacity per stow class (main gun, autocannon, missile) of a stock vehicle: the
    /// most it carries in any year of service (dated stowage entries are alternatives).
    pub fn stow_capacity(&self, vehicle: &str) -> [u32; 3] {
        let Some(v) = self.vehicle(vehicle) else { return [0; 3] };
        let to = v.in_service.to.unwrap_or(2035).min(2035);
        let mut best = [0u32; 3];
        for y in v.in_service.from..=to.max(v.in_service.from) {
            let mut n = [0u32; 3];
            for l in v.armament.load.iter().filter(|l| l.stowed_in(y)) {
                if let Some(a) = self.ammo(&l.ammo) {
                    n[class_index(a.stow_class())] += l.count;
                }
            }
            for k in 0..3 {
                best[k] = best[k].max(n[k]);
            }
        }
        best
    }

    /// Resolve a configuration into a plain vehicle definition, or say why it cannot be built.
    pub fn resolve(&self, cfg: &VehicleConfig) -> Result<VehicleDef, String> {
        let base = self.vehicle(&cfg.base).ok_or_else(|| format!("UNKNOWN VEHICLE {}", cfg.base))?;
        if cfg.base.contains(CONFIG_SEP) {
            return Err("A CONFIGURATION IS BUILT ON A STOCK VEHICLE".into());
        }
        let name = cfg.name.trim();
        if name.is_empty() || name.contains(CONFIG_SEP) {
            return Err("CONFIGURATION NEEDS A NAME".into());
        }
        let mut v = base.clone();
        let mut chosen: Vec<&ModuleDef> = Vec::new();
        for id in &cfg.modules {
            let m = self.module(id).ok_or_else(|| format!("UNKNOWN MODULE {id}"))?;
            if chosen.iter().any(|c| c.slot == m.slot) {
                return Err(format!("TWO MODULES IN {}", m.slot.label()));
            }
            if !m.fits(&base.id, cfg.what_if) {
                let why = if m.what_if.contains(&base.id) { " (WHAT-IF ONLY)" } else { "" };
                return Err(format!("{} DOES NOT FIT {}{why}", m.name, base.name));
            }
            chosen.push(m);
        }
        chosen.sort_by_key(|m| m.slot);
        let mut mass = base.mobility.combat_mass_kg.get();
        let mut gun_from = base.id.clone();
        let mut fcs_from = base.id.clone();
        let mut names = Vec::new();
        for m in &chosen {
            let stock = self
                .stock_module(&base.id, m.slot)
                .ok_or_else(|| format!("NO STOCK {} RECORDED FOR {}", m.slot.label(), base.name))?;
            // The vehicle's own block stays as it is (its stock module may borrow a sibling's
            // numbers, e.g. the A2's gun is the A1's, but its load, racks and dated blocks are
            // its own).
            if m.id == stock.id {
                continue;
            }
            mass += m.mass_kg.get() - stock.mass_kg.get();
            v.in_service = intersect(&v.in_service, &m.in_service);
            names.push(m.name.clone());
            let donor = match &m.donor {
                Some(d) => Some(self.vehicle(d).ok_or_else(|| format!("{}: UNKNOWN DONOR {d}", m.id))?),
                None => None,
            };
            match (m.slot, donor) {
                (Slot::MainGun, Some(d)) => {
                    v.armament.gun = d.armament.gun.clone();
                    v.armament.reload_s = d.armament.reload_s.clone();
                    v.armament.max_engagement_range_m = d.armament.max_engagement_range_m.clone();
                    v.armament.load = d.armament.load.clone();
                    gun_from = d.id.clone();
                }
                (Slot::Sights, Some(d)) => v.sensors = d.sensors.clone(),
                (Slot::FireControl, Some(d)) => {
                    v.fire_control = d.fire_control.clone();
                    fcs_from = d.id.clone();
                }
                (Slot::Armour, Some(d)) => {
                    let era = v.armour.era.take();
                    let (aps, screen) = (v.armour.aps.take(), v.armour.roof_screen.take());
                    v.armour = d.armour.clone();
                    v.armour.era = era;
                    v.armour.aps = aps;
                    v.armour.roof_screen = screen;
                }
                (Slot::Aps, _) => v.armour.aps = m.aps.clone(),
                (Slot::Screen, _) => v.armour.roof_screen = m.roof_screen.clone(),
                (Slot::Camouflage, _) => v.camouflage = m.camouflage.clone(),
                (Slot::Era, d) => v.armour.era = d.and_then(|d| d.armour.era.clone()),
                (Slot::Powerpack, Some(d)) => {
                    v.mobility.engine_power_w = d.mobility.engine_power_w.clone();
                    v.mobility.drivetrain_efficiency = d.mobility.drivetrain_efficiency.clone();
                    v.mobility.fuel_idle_lph = d.mobility.fuel_idle_lph.clone();
                    v.mobility.fuel_per_kwh_l = d.mobility.fuel_per_kwh_l.clone();
                }
                (slot, None) => return Err(format!("{}: {} NEEDS A DONOR", m.id, slot.label())),
            }
        }
        if !cfg.load.is_empty() {
            let ok = self.compatible_rounds(&v, &fcs_from);
            let cap = self.stow_capacity(&gun_from);
            let mut load = Vec::new();
            for (a, n) in &cfg.load {
                if *n == 0 {
                    continue;
                }
                let d = self.ammo(a).ok_or_else(|| format!("UNKNOWN ROUND {a}"))?;
                if !ok.contains(a) {
                    return Err(format!("{} DOES NOT FIT THE {}", d.name, v.armament.gun));
                }
                if load.iter().any(|l: &AmmoLoad| &l.ammo == a) {
                    return Err(format!("{} LISTED TWICE", d.name));
                }
                // Keep the stand-off preference the data gives this round on any vehicle.
                let prefer = self
                    .vehicles
                    .iter()
                    .flat_map(|x| &x.armament.load)
                    .find(|l| &l.ammo == a && l.prefer_beyond_m.is_some())
                    .and_then(|l| l.prefer_beyond_m.clone());
                load.push(AmmoLoad { ammo: a.clone(), count: *n, prefer_beyond_m: prefer, in_service: None });
            }
            let have = load_by_class(self, &cfg.load);
            for (k, label) in ["MAIN GUN", "AUTOCANNON", "MISSILE"].iter().enumerate() {
                if have[k] > cap[k] {
                    return Err(format!("{} ROUNDS {} OVER THE {} THE RACKS HOLD", label, have[k], cap[k]));
                }
            }
            v.armament.load = load;
        }
        v.mobility.combat_mass_kg = Stat {
            value: mass,
            source: format!("{} with the modules' installed masses", base.mobility.combat_mass_kg.source),
            confidence: if chosen.iter().all(|m| m.is_stock(&base.id)) {
                base.mobility.combat_mass_kg.confidence
            } else {
                crate::Confidence::Estimate
            },
            notes: Some("The base vehicle's combat mass plus each module's installed mass less that of the block it replaces (sources in the modules).".into()),
        };
        v.id = cfg.id();
        v.name = format!("{} ({name})", base.name);
        if !names.is_empty() {
            v.mirrors = format!("{} with {}", base.mirrors, names.join(", "));
        }
        Ok(v)
    }

    /// What a configuration may be loaded with: the rounds its gun takes and the racks'
    /// capacity per stow class (from the gun's donor, else the base).
    pub fn loadable(&self, cfg: &VehicleConfig) -> Result<(Vec<String>, [u32; 3]), String> {
        let bare = VehicleConfig { load: Vec::new(), ..cfg.clone() };
        let v = self.resolve(&bare)?;
        let from = |slot: Slot| {
            cfg.modules
                .iter()
                .filter_map(|m| self.module(m))
                .find(|m| m.slot == slot && !m.is_stock(&cfg.base))
                .and_then(|m| m.donor.clone())
                .unwrap_or_else(|| cfg.base.clone())
        };
        Ok((self.compatible_rounds(&v, &from(Slot::FireControl)), self.stow_capacity(&from(Slot::MainGun))))
    }

    /// This data set plus the scenario's configured vehicles (the same `Arc` when it has none).
    pub fn with_configs(self: &Arc<Self>, configs: &[VehicleConfig]) -> Result<Arc<Self>, String> {
        if configs.is_empty() {
            return Ok(self.clone());
        }
        Ok(Arc::new(self.plus_configs(configs)?))
    }

    /// A copy of this data set with the configured vehicles added (replacing any of the same id).
    pub fn plus_configs(&self, configs: &[VehicleConfig]) -> Result<Self, String> {
        let mut ds = self.clone();
        for c in configs {
            let v = self.resolve(c).map_err(|e| format!("{}: {e}", c.id()))?;
            ds.vehicles.retain(|x| x.id != v.id);
            ds.vehicles.push(v);
        }
        ds.vehicles.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(ds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ds() -> DataSet {
        DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
    }

    fn ron<T: Serialize>(x: &T) -> String {
        crate::ron_options().to_string(x).unwrap()
    }

    fn cfg(base: &str, modules: &[&str], what_if: bool) -> VehicleConfig {
        VehicleConfig {
            name: "TEST".into(),
            base: base.into(),
            modules: modules.iter().map(|s| s.to_string()).collect(),
            load: Vec::new(),
            what_if,
        }
    }

    /// The module data can never drift from the vehicle files: every vehicle with stock modules,
    /// configured with all of them, resolves to its own file's numbers.
    #[test]
    fn stock_modules_resolve_to_the_vehicle_file() {
        let ds = ds();
        let mut checked = 0;
        for v in &ds.vehicles {
            let stock: Vec<&str> =
                Slot::ALL.iter().filter_map(|s| ds.stock_module(&v.id, *s)).map(|m| m.id.as_str()).collect();
            if stock.is_empty() {
                continue;
            }
            let r = ds.resolve(&cfg(&v.id, &stock, false)).unwrap();
            assert_eq!(ron(&r.sensors), ron(&v.sensors), "{}", v.id);
            assert_eq!(ron(&r.fire_control), ron(&v.fire_control), "{}", v.id);
            assert_eq!(ron(&r.armament), ron(&v.armament), "{}", v.id);
            assert_eq!(ron(&r.armour), ron(&v.armour), "{}", v.id);
            assert_eq!(r.mobility.combat_mass_kg.get(), v.mobility.combat_mass_kg.get(), "{}", v.id);
            assert_eq!(r.mobility.engine_power_w.get(), v.mobility.engine_power_w.get(), "{}", v.id);
            assert_eq!((r.in_service.from, r.in_service.to), (v.in_service.from, v.in_service.to), "{}", v.id);
            checked += 1;
        }
        assert!(checked >= 6, "the M1 and T-72 families have modules");
    }

    /// The 120 mm gun on the A0 hull is a what-if: refused in HISTORICAL; with WHAT-IF the
    /// vehicle gets the A1's gun, racks (40 rounds) and 0.4 t more mass.
    #[test]
    fn a_gun_swap_brings_the_donor_gun_racks_and_mass() {
        let ds = ds();
        let a0 = ds.vehicle("m1").unwrap();
        assert!(ds.resolve(&cfg("m1", &["gun_120_m256"], false)).unwrap_err().contains("WHAT-IF ONLY"));
        let r = ds.resolve(&cfg("m1", &["gun_120_m256"], true)).unwrap();
        assert_eq!(r.armament.gun, "120 MM SMOOTHBORE");
        assert!((r.mobility.combat_mass_kg.get() - a0.mobility.combat_mass_kg.get() - 400.0).abs() < 1e-6);
        assert_eq!(r.in_service.from, 1985, "the 120 mm gun's date");
        assert_eq!(ds.stow_capacity("m1a1")[0], 40);
        assert_eq!(ds.stow_capacity("m1")[0], 55);
        assert_eq!(r.id, "m1~TEST");
        assert_eq!(r.name, "M1 (TEST)");
        // Its armour, sights and engine stay the A0's.
        assert_eq!(ron(&r.armour), ron(&a0.armour));
        assert_eq!(ron(&r.sensors), ron(&a0.sensors));
    }

    #[test]
    fn loads_are_checked_against_the_gun_and_the_racks() {
        let ds = ds();
        let mut c = cfg("m1a1", &[], false);
        c.load = vec![("apfsds_120a".into(), 36), ("heat_120a".into(), 4)];
        let r = ds.resolve(&c).unwrap();
        assert_eq!(r.armament.load.iter().map(|l| l.count).sum::<u32>(), 40);
        c.load = vec![("apfsds_120a".into(), 41)];
        assert!(ds.resolve(&c).unwrap_err().contains("OVER THE 40"));
        c.load = vec![("apfsds_125a".into(), 10)];
        assert!(ds.resolve(&c).unwrap_err().contains("DOES NOT FIT"));
        // Gun-launched missiles need the guidance set: the T-90A's, not the T-72A's.
        let mut k = cfg("t72a", &[], false);
        k.load = vec![("atgm_refleks".into(), 4)];
        assert!(ds.resolve(&k).is_err());
        let mut k = cfg("t90a", &[], false);
        k.load = vec![("atgm_refleks".into(), 6), ("apfsds_125c".into(), 34)];
        let r = ds.resolve(&k).unwrap();
        assert!(
            r.armament.load.iter().any(|l| l.ammo == "atgm_refleks" && l.prefer_beyond_m.is_some()),
            "keeps the stand-off rule"
        );
        assert_eq!(ds.compatible_rounds(ds.vehicle("m1").unwrap(), "m1").len(), 4);
    }

    /// Kontakt-5 class ERA: historical on the T-72B, a what-if on the T-72A; dates never widen.
    #[test]
    fn era_kits_fit_by_the_sources_and_keep_their_dates() {
        let ds = ds();
        let b = ds.resolve(&cfg("t72b", &["era_k5"], false)).unwrap();
        assert_eq!(
            b.armour.era.as_ref().unwrap().tiles,
            ds.vehicle("t90a").unwrap().armour.era.as_ref().unwrap().tiles
        );
        assert_eq!(b.in_service.from, 1992);
        assert!((b.mobility.combat_mass_kg.get() - 44500.0 - 800.0).abs() < 1e-6, "K-5 is 0.8 t over K-1");
        assert!(ds.resolve(&cfg("t72a", &["era_k5"], false)).is_err());
        assert!(ds.resolve(&cfg("t72a", &["era_k5"], true)).is_ok());
        let bare = ds.resolve(&cfg("t72b", &["era_none"], false)).unwrap();
        assert!(bare.armour.era.is_none());
        assert!(ds.resolve(&cfg("t72b", &["era_k1", "era_k5"], false)).unwrap_err().contains("TWO MODULES"));
        assert!(!ds.modules_for("t72a", Slot::Era, false).iter().any(|m| m.id == "era_k5"));
        assert!(ds.modules_for("t72a", Slot::Era, true).iter().any(|m| m.id == "era_k5"));
        assert!(ds.modules_for("bmp2", Slot::Era, true).is_empty(), "no stock module, nothing to swap");
    }

    #[test]
    fn with_configs_adds_resolved_vehicles_only_when_there_are_any() {
        let ds = Arc::new(ds());
        assert!(Arc::ptr_eq(&ds, &ds.with_configs(&[]).unwrap()));
        let c = cfg("t72b", &["era_k5"], false);
        let more = ds.with_configs(std::slice::from_ref(&c)).unwrap();
        assert!(more.vehicle("t72b~TEST").is_some());
        assert!(more.vehicles.windows(2).all(|w| w[0].id < w[1].id), "sorted, so iteration stays deterministic");
        let mut bad = c;
        bad.name = String::new();
        assert!(ds.with_configs(&[bad]).is_err());
    }
}
