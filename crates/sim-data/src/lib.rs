//! Data definitions and loaders: vehicles, terrain classes, scenarios.
//!
//! Every numeric stat is a [`Stat`] carrying its source and confidence (CLAUDE.md data rules).
//! Units are SI throughout (m, s, kg, W, rad).

pub mod air;
pub mod battle;
pub mod combat;
pub mod combat_id;
pub mod comms;
pub mod config;
pub mod crew;
pub mod doctrine;
pub mod fires;
pub mod infantry;
pub mod legacy;
pub mod logistics;
pub mod obstacles;
pub mod orbat;
pub mod scenario;
pub mod smoke;
pub mod stat;
pub mod terrain;
pub mod validate;
pub mod vehicle;

use std::path::{Path, PathBuf};

pub use air::*;
pub use battle::*;
pub use combat::*;
pub use combat_id::*;
pub use comms::*;
pub use config::*;
pub use doctrine::*;
pub use fires::*;
pub use infantry::*;
pub use logistics::*;
pub use obstacles::*;
pub use orbat::*;
pub use scenario::*;
pub use smoke::*;
pub use stat::*;
pub use terrain::*;
pub use validate::*;
pub use vehicle::*;

#[derive(Debug)]
pub struct DataError {
    pub path: PathBuf,
    pub message: String,
}

impl std::fmt::Display for DataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for DataError {}

pub fn load_ron<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, DataError> {
    let text =
        std::fs::read_to_string(path).map_err(|e| DataError { path: path.to_owned(), message: e.to_string() })?;
    ron_options().from_str(&text).map_err(|e| DataError { path: path.to_owned(), message: e.to_string() })
}

/// RON options for all data files: optional fields may be written without `Some(..)`.
pub fn ron_options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

/// Everything loaded from `data/`. Collections are sorted by id so iteration is deterministic.
#[derive(Debug, Clone)]
pub struct DataSet {
    pub vehicles: Vec<VehicleDef>,
    pub squads: Vec<SquadDef>,
    pub ammo: Vec<AmmoDef>,
    pub doctrine: Vec<DoctrinePack>,
    /// Orders of battle for generated battles, one per doctrine pack that has `orbat.ron`.
    pub orbats: Vec<Orbat>,
    /// Workshop modules (`data/modules/*.ron`), sorted by id.
    pub modules: Vec<ModuleDef>,
    pub detection: DetectionModel,
    pub damage: DamageTables,
    pub penetration: PenetrationModel,
    pub smoke: SmokeModel,
    pub weather: WeatherTable,
    pub fires: FireSupportModel,
    pub logistics: LogisticsModel,
    pub obstacles: ObstacleModel,
    pub infantry: InfantryModel,
    /// Radios and jammers (M8e, `data/combat/comms.ron`).
    pub comms: CommsModel,
    /// Combat identification and position reporting (M8e2, `data/combat/combat_id.ron`).
    pub combat_id: CombatIdModel,
    /// Attack aircraft and attack helicopters (`data/aircraft`), sorted by id (plan AIR-SUPPORT).
    pub aircraft: Vec<AircraftDef>,
    /// Air support and air defence model (`data/combat/air.ron`).
    pub air: AirModel,
    /// Crew quality levels (TODO Q7, `data/combat/crew.ron`).
    pub crew: crew::CrewModel,
    pub terrain: TerrainData,
}

/// A pack folder holds either a full `doctrine.ron` or an `inherit.ron` naming a base pack.
fn is_pack(doctrine_ron: &Path) -> bool {
    doctrine_ron.exists() || doctrine_ron.with_file_name("inherit.ron").exists()
}

fn ron_files(dir: &Path) -> Result<Vec<PathBuf>, DataError> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| DataError { path: dir.to_owned(), message: e.to_string() })?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ron"))
        .collect();
    paths.sort();
    Ok(paths)
}

impl DataSet {
    pub fn load(root: &Path) -> Result<Self, DataError> {
        let mut vehicles = Vec::new();
        for p in ron_files(&root.join("vehicles"))? {
            vehicles.push(load_ron::<VehicleDef>(&p)?);
        }
        vehicles.sort_by(|a, b| a.id.cmp(&b.id));
        let mut squads = Vec::new();
        for p in ron_files(&root.join("infantry"))? {
            squads.push(load_ron::<SquadDef>(&p)?);
        }
        squads.sort_by(|a, b| a.id.cmp(&b.id));
        let mut ammo = Vec::new();
        for p in ron_files(&root.join("ammo"))? {
            ammo.push(load_ron::<AmmoDef>(&p)?);
        }
        ammo.sort_by(|a, b| a.id.cmp(&b.id));
        let mut doctrine = Vec::new();
        let ddir = root.join("doctrine");
        let mut packs: Vec<PathBuf> = std::fs::read_dir(&ddir)
            .map_err(|e| DataError { path: ddir.clone(), message: e.to_string() })?
            .filter_map(|e| e.ok().map(|e| e.path().join("doctrine.ron")))
            .filter(|p| is_pack(p))
            .collect();
        packs.sort();
        // Mods (TODO I6, decision #5: national doctrines are data packs, never code branches):
        // `mods/<mod>/doctrine/<pack>/` adds packs after the base ones, mods in name order.
        let mut mods: Vec<PathBuf> = std::fs::read_dir(root.join("mods"))
            .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path().join("doctrine"))).filter(|p| p.is_dir()).collect())
            .unwrap_or_default();
        mods.sort();
        for m in mods {
            let mut more: Vec<PathBuf> = std::fs::read_dir(&m)
                .map_err(|e| DataError { path: m.clone(), message: e.to_string() })?
                .filter_map(|e| e.ok().map(|e| e.path().join("doctrine.ron")))
                .filter(|p| is_pack(p))
                .collect();
            more.sort();
            packs.extend(more);
        }
        let mut orbats = Vec::new();
        for p in packs {
            let pack = if p.exists() {
                load_ron::<DoctrinePack>(&p)?
            } else {
                // A pack that only fields a different force (a national order of battle) names
                // the pack whose doctrine it keeps unchanged (`inherit.ron`).
                let ip = p.with_file_name("inherit.ron");
                let i = load_ron::<PackInherit>(&ip)?;
                let Some(base) = doctrine.iter().find(|d: &&DoctrinePack| d.id == i.base) else {
                    return Err(DataError {
                        path: ip,
                        message: format!(
                            "base doctrine pack '{}' is not loaded (built-in packs and mods earlier in name order only)",
                            i.base
                        ),
                    });
                };
                DoctrinePack {
                    id: i.id,
                    name: i.name,
                    source: format!("{}; doctrine of {}: {}", i.source, base.id, base.source),
                    ..base.clone()
                }
            };
            if doctrine.iter().any(|d: &DoctrinePack| d.id == pack.id) {
                return Err(DataError { path: p, message: format!("doctrine pack id '{}' is already taken", pack.id) });
            }
            let op = p.with_file_name("orbat.ron");
            if op.exists() {
                let mut o = load_ron::<Orbat>(&op)?;
                o.pack = pack.id.clone();
                orbats.push(o);
            }
            doctrine.push(pack);
        }
        let mut modules = Vec::new();
        let mdir = root.join("modules");
        if mdir.is_dir() {
            for p in ron_files(&mdir)? {
                modules.extend(load_ron::<Vec<ModuleDef>>(&p)?);
            }
        }
        modules.sort_by(|a, b| a.id.cmp(&b.id));
        let mut aircraft = Vec::new();
        let adir = root.join("aircraft");
        if adir.is_dir() {
            for p in ron_files(&adir)? {
                aircraft.push(load_ron::<AircraftDef>(&p)?);
            }
        }
        aircraft.sort_by(|a, b| a.id.cmp(&b.id));
        let terrain = TerrainData {
            landcover: load_ron(&root.join("terrain/landcover.ron"))?,
            soils: load_ron(&root.join("terrain/soils.ron"))?,
            buildings: load_ron(&root.join("terrain/buildings.ron"))?,
            foot: load_ron(&root.join("terrain/foot.ron"))?,
            bridges: load_ron(&root.join("terrain/bridges.ron"))?,
            seasons: load_ron(&root.join("terrain/seasons.ron"))?,
        };
        terrain.validate().map_err(|message| DataError { path: root.join("terrain"), message })?;
        let ds = Self {
            vehicles,
            squads,
            ammo,
            doctrine,
            orbats,
            modules,
            detection: load_ron(&root.join("combat/detection.ron"))?,
            damage: load_ron(&root.join("combat/damage.ron"))?,
            penetration: load_ron(&root.join("combat/penetration.ron"))?,
            smoke: load_ron(&root.join("combat/smoke.ron"))?,
            weather: load_ron(&root.join("combat/weather.ron"))?,
            fires: load_ron(&root.join("combat/fires.ron"))?,
            logistics: load_ron(&root.join("combat/logistics.ron"))?,
            obstacles: load_ron(&root.join("combat/obstacles.ron"))?,
            infantry: load_ron(&root.join("combat/infantry.ron"))?,
            comms: load_ron(&root.join("combat/comms.ron"))?,
            combat_id: load_ron(&root.join("combat/combat_id.ron"))?,
            aircraft,
            air: load_ron(&root.join("combat/air.ron"))?,
            crew: load_ron(&root.join("combat/crew.ron"))?,
            terrain,
        };
        ds.obstacles.validate().map_err(|message| DataError { path: root.join("combat/obstacles.ron"), message })?;
        for a in &ds.ammo {
            let bad = |what: &str| DataError { path: root.join("ammo"), message: format!("{}: {what}", a.id) };
            match a.kind {
                AmmoKind::Apfsds if a.rod().is_none() => return Err(bad("APFSDS needs rod_length/diameter/density")),
                AmmoKind::Apds | AmmoKind::Heat | AmmoKind::HeFrag if a.flat_penetration_mm.is_none() => {
                    return Err(bad("needs flat_penetration_mm"));
                }
                AmmoKind::Smoke => match &a.smoke {
                    Some(s) if ds.smoke.kind(&s.kind).is_some() => {}
                    _ => return Err(bad("smoke round needs a known smoke kind")),
                },
                _ => {}
            }
        }
        // A battery's own shell charge scales its bursts (TODO NAT18): it must be positive.
        if let Some(b) = ds.fires.batteries.iter().find(|b| b.shell_charge_kg.as_ref().is_some_and(|c| c.get() <= 0.0))
        {
            return Err(DataError {
                path: root.join("combat/fires.ron"),
                message: format!("{}: shell_charge_kg must be positive", b.id),
            });
        }
        // Aircraft loads name known rounds; jet stores say how they are delivered (plan AIR §3.4).
        for ac in &ds.aircraft {
            let bad = |msg: String| DataError { path: root.join("aircraft"), message: format!("{}: {msg}", ac.id) };
            if ac.loads.is_empty() {
                return Err(bad("no loads".into()));
            }
            for l in ac.loads.iter().flat_map(|l| &l.items) {
                let a = ds.ammo(&l.ammo).ok_or_else(|| bad(format!("unknown ammunition '{}'", l.ammo)))?;
                if ac.kind == AirKind::FixedWing && a.delivery.is_none() {
                    return Err(bad(format!("'{}' has no air delivery", a.id)));
                }
            }
            if ac.kind == AirKind::Helicopter && (ac.flight.masked_hover_m.is_none() || ac.flight.unmask_m.is_none()) {
                return Err(bad("a helicopter needs masked_hover_m and unmask_m".into()));
            }
            if ac.kind == AirKind::FixedWing
                && (ac.flight.ip_m.is_none() || ac.flight.popup_m.is_none() || ac.flight.apex_m.is_none())
            {
                return Err(bad("a jet needs ip_m, popup_m and apex_m".into()));
            }
        }
        for m in &ds.modules {
            let bad = |msg: String| DataError { path: root.join("modules"), message: format!("{}: {msg}", m.id) };
            if ds.modules.iter().filter(|x| x.id == m.id).count() > 1 {
                return Err(bad("duplicate id".into()));
            }
            let donor = match &m.donor {
                Some(d) => Some(ds.vehicle(d).ok_or_else(|| bad(format!("unknown donor '{d}'")))?),
                None if matches!(m.slot, Slot::Era | Slot::Aps | Slot::Screen | Slot::Camouflage) => None,
                None => return Err(bad("needs a donor".into())),
            };
            if m.slot == Slot::Era && donor.is_some_and(|d| d.armour.era.is_none()) {
                return Err(bad("donor has no ERA".into()));
            }
            for v in m.stock.iter().chain(&m.fits).chain(&m.what_if) {
                if ds.vehicle(v).is_none() {
                    return Err(bad(format!("unknown vehicle '{v}'")));
                }
            }
            for v in &m.stock {
                if ds.modules.iter().any(|x| x.id != m.id && x.slot == m.slot && x.is_stock(v)) {
                    return Err(bad(format!("{v} has two stock modules in one slot")));
                }
            }
            if !m.what_if.is_empty() && m.what_if_note.is_none() {
                return Err(bad("what_if fits need a what_if_note".into()));
            }
        }
        for o in &ds.orbats {
            let bad = |m: String| DataError { path: root.join("doctrine").join(&o.pack).join("orbat.ron"), message: m };
            for t in &o.templates {
                if t.vehicles == 0 || t.prefer.is_empty() {
                    return Err(bad(format!("{}: needs vehicles", t.id)));
                }
                if let Some(v) = t.prefer.iter().find(|v| ds.vehicle(v).is_none()) {
                    return Err(bad(format!("{}: unknown vehicle '{v}'", t.id)));
                }
                if let Some(q) = t.squad_types.iter().find(|q| ds.squad(q).is_none()) {
                    return Err(bad(format!("{}: unknown squad '{q}'", t.id)));
                }
                if t.squads > t.vehicles || (t.squads > 0 && t.squad_types.is_empty()) {
                    return Err(bad(format!("{}: one squad per carrier at most, and squad types", t.id)));
                }
            }
            if let Some(b) = o.batteries.iter().chain(&o.mortars).find(|b| ds.fires.battery(b).is_none()) {
                return Err(bad(format!("unknown battery '{b}'")));
            }
            if let Some(m) = o.mines.iter().find(|m| ds.obstacles.mine(m).is_none()) {
                return Err(bad(format!("unknown mine '{m}'")));
            }
        }
        for s in &ds.squads {
            if ds.vehicle(&s.id).is_some() || s.men == 0 || s.weapons.is_empty() {
                return Err(DataError {
                    path: root.join("infantry"),
                    message: format!("{}: squad ids must differ from vehicle ids; needs men and weapons", s.id),
                });
            }
            for w in &s.anti_armour {
                let bad = w.load.is_empty() || w.count == 0 || w.load.iter().any(|l| ds.ammo(&l.ammo).is_none());
                if bad {
                    return Err(DataError {
                        path: root.join("infantry"),
                        message: format!("{}: {} needs launchers and known rounds", s.id, w.name),
                    });
                }
            }
        }
        for v in &ds.vehicles {
            // Supply trucks carry cargo and nothing to shoot; fighting vehicles carry no cargo.
            let support = v.class == VehicleClass::Support;
            if support != v.cargo.is_some() || (support && !v.armament.load.is_empty()) {
                return Err(DataError {
                    path: root.join("vehicles"),
                    message: format!("{}: a support vehicle has cargo and an empty load, others no cargo", v.id),
                });
            }
            // Recovery vehicles carry tow gear and nothing to shoot (plan M8C-RECOVERY §3).
            let recovery = v.class == VehicleClass::Recovery;
            if recovery != v.recovery.is_some() || (recovery && (!v.armament.load.is_empty() || v.coax.is_some())) {
                return Err(DataError {
                    path: root.join("vehicles"),
                    message: format!("{}: a recovery vehicle has tow gear and no weapons, others no tow gear", v.id),
                });
            }
            for l in &v.armament.load {
                if ds.ammo(&l.ammo).is_none() {
                    return Err(DataError {
                        path: root.join("vehicles"),
                        message: format!("{}: unknown ammo '{}'", v.id, l.ammo),
                    });
                }
            }
            let kinds =
                v.smoke_launcher.iter().flat_map(|l| &l.kinds).chain(v.engine_smoke.iter().flat_map(|e| &e.kinds));
            for k in kinds {
                if ds.smoke.kind(k).is_none() {
                    return Err(DataError {
                        path: root.join("vehicles"),
                        message: format!("{}: unknown smoke kind '{k}'", v.id),
                    });
                }
            }
        }
        Ok(ds)
    }

    pub fn ammo(&self, id: &str) -> Option<&AmmoDef> {
        self.ammo.iter().find(|a| a.id == id)
    }

    pub fn doctrine_pack(&self, id: &str) -> Option<&DoctrinePack> {
        self.doctrine.iter().find(|d| d.id == id)
    }

    pub fn orbat(&self, pack: &str) -> Option<&Orbat> {
        self.orbats.iter().find(|o| o.pack == pack)
    }

    pub fn load_scenario(root: &Path, id: &str) -> Result<ScenarioDef, DataError> {
        let mut def: ScenarioDef = load_ron(&root.join("scenarios").join(format!("{id}.ron")))?;
        legacy::upgrade_scenario(&mut def);
        Ok(def)
    }

    /// Ids of every scenario in `data/scenarios/`, sorted.
    pub fn scenario_ids(root: &Path) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(root.join("scenarios"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                (p.extension()? == "ron").then(|| p.file_stem()?.to_str().map(str::to_owned))?
            })
            .collect();
        ids.sort();
        ids
    }

    /// Maps the shipped scenarios name, one entry per map id, in scenario order (the quick
    /// battle's map list: each has a recipe and seed, so it can be generated on first use).
    pub fn scenario_maps(root: &Path) -> Vec<MapRef> {
        let mut out: Vec<MapRef> = Vec::new();
        for id in Self::scenario_ids(root) {
            if let Ok(s) = Self::load_scenario(root, &id)
                && !out.iter().any(|m| m.id == s.map.id)
            {
                out.push(s.map);
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Write a scenario to `data/scenarios/<id>.ron` (scenario editor). Returns the path.
    pub fn save_scenario(root: &Path, def: &ScenarioDef) -> Result<PathBuf, DataError> {
        let path = root.join("scenarios").join(format!("{}.ron", def.id));
        let err = |message: String| DataError { path: path.clone(), message };
        let text = ron_options()
            .to_string_pretty(def, ron::ser::PrettyConfig::default().struct_names(false))
            .map_err(|e| err(e.to_string()))?;
        std::fs::write(&path, text).map_err(|e| err(e.to_string()))?;
        Ok(path)
    }

    /// Vehicles in service in `year` (era is data).
    pub fn vehicles_in_service(&self, year: i32) -> impl Iterator<Item = &VehicleDef> {
        self.vehicles.iter().filter(move |v| v.in_service.contains(year))
    }

    pub fn vehicle(&self, id: &str) -> Option<&VehicleDef> {
        self.vehicles.iter().find(|v| v.id == id)
    }

    pub fn aircraft(&self, id: &str) -> Option<&AircraftDef> {
        self.aircraft.iter().find(|a| a.id == id)
    }

    pub fn squad(&self, id: &str) -> Option<&SquadDef> {
        self.squads.iter().find(|s| s.id == id)
    }
}

/// Locate the repository `data/` directory: `$TANKS_DATA`, else walk up from the current dir.
/// Locate the `data/` directory: `$TANKS_DATA`, else search upward from the current directory
/// (development: run from anywhere in the repository), else upward from the executable's folder
/// (a packaged release launched from a shortcut or another directory).
pub fn find_data_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TANKS_DATA") {
        return Some(PathBuf::from(p));
    }
    let cwd = std::env::current_dir().ok();
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    cwd.into_iter().chain(exe_dir).find_map(|start| find_data_from(&start))
}

/// The nearest `data/` directory (one holding `vehicles/`) in `start` or its ancestors.
pub fn find_data_from(start: &Path) -> Option<PathBuf> {
    start.ancestors().map(|d| d.join("data")).find(|c| c.join("vehicles").is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_found_from_a_nested_folder_and_not_from_an_empty_one() {
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let found = find_data_from(&here.join("src")).expect("data/ above the crate");
        assert!(found.join("vehicles").is_dir());
        let empty = std::env::temp_dir().join("tanks-no-data-here");
        std::fs::create_dir_all(&empty).unwrap();
        // Unless a parent of the temp dir happens to hold a data/ folder with vehicles/.
        assert!(find_data_from(&empty).is_none_or(|d| d.join("vehicles").is_dir()));
    }

    /// M8c slice 6: each side has a cargo and a fuel truck in service from the 1980s, unarmed.
    #[test]
    fn supply_trucks_load_with_cargo_and_no_weapons() {
        let ds = DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap();
        for (id, ammo, fuel) in
            [("m977", true, false), ("m978", false, true), ("ural4320", true, false), ("atz5", false, true)]
        {
            let v = ds.vehicle(id).expect(id);
            let c = v.cargo.as_ref().unwrap();
            assert_eq!(v.class, VehicleClass::Support);
            assert!(v.armament.load.is_empty() && v.coax.is_none(), "{id} is unarmed");
            assert_eq!((c.main_gun_rounds > 0, c.fuel_l.get() > 0.0), (ammo, fuel), "{id}");
            assert!(v.in_service.contains(1985), "{id} in service for the Cold War scenarios");
        }
    }

    /// M8c slice 7: each side has an unarmed recovery vehicle in service from the mid-1980s.
    #[test]
    fn recovery_vehicles_load_with_tow_gear_and_no_weapons() {
        let ds = DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap();
        for id in ["m88a1", "brem1"] {
            let v = ds.vehicle(id).expect(id);
            let r = v.recovery.as_ref().unwrap();
            assert_eq!(v.class, VehicleClass::Recovery);
            assert!(v.armament.load.is_empty() && v.coax.is_none() && v.cargo.is_none(), "{id} is unarmed");
            assert!(r.tow_speed_mps.get() > 0.0 && r.rated_tow_kg.get() > 40_000.0, "{id}");
            assert!(v.in_service.contains(1985), "{id} in service for the Cold War scenarios");
            // Heavier than rated: slower in proportion; lighter: the rated speed.
            let m = r.rated_tow_kg.get();
            assert_eq!(r.tow_speed(m * 0.5), r.tow_speed_mps.get());
            assert!((r.tow_speed(m * 1.25) - r.tow_speed_mps.get() * 0.8).abs() < 1e-9);
        }
    }

    #[test]
    fn every_listed_scenario_loads() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let ids = DataSet::scenario_ids(&root);
        assert!(ids.contains(&"m1-move".to_owned()) && ids.contains(&"m5-hold-the-village".to_owned()));
        assert!(ids.windows(2).all(|w| w[0] < w[1]));
        for id in &ids {
            let s = DataSet::load_scenario(&root, id).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!(&s.id, id);
        }
    }

    #[test]
    fn supply_points_round_trip_and_default_to_empty() {
        let text = r#"(name: "BLUE", doctrine: "western-combined", units: [],
            supply_points: [(callsign: "SP 1", position: (100.0, 200.0), fuel_l: 4000.0,
                rounds: [("apfsds_120a", 80)], smoke_salvos: 8)])"#;
        let side: SideDef = ron_options().from_str(text).unwrap();
        let sp = &side.supply_points[0];
        assert_eq!((sp.callsign.as_str(), sp.fuel_l, sp.smoke_salvos, sp.unlimited), ("SP 1", 4000.0, 8, false));
        assert_eq!(sp.rounds, vec![("apfsds_120a".to_owned(), 80)]);
        let back: SideDef = ron_options().from_str(&ron_options().to_string(&side).unwrap()).unwrap();
        assert_eq!(back.supply_points[0].rounds, sp.rounds);
        let none: SideDef = ron_options().from_str(r#"(name: "RED", doctrine: "generic-opfor", units: [])"#).unwrap();
        assert!(none.supply_points.is_empty());
        let ser = ron_options().to_string(&none).unwrap();
        assert!(!ser.contains("supply_points"), "omitted when empty, so old files stay unchanged");
    }

    #[test]
    fn logistics_events_round_trip_and_default_to_empty() {
        let text = r#"[(at_s: 1800.0, side: 0, platoons: ["1"], kind: Rearm(fraction: 0.5)),
            (at_s: 2400.0, side: 1, kind: Battery(callsign: "HAMMER", he: 60))]"#;
        let ev: Vec<LogisticsEventDef> = ron_options().from_str(text).unwrap();
        assert_eq!(ev[0].kind, LogisticsKind::Rearm { fraction: 0.5 });
        assert!(ev[1].platoons.is_empty(), "empty = every platoon");
        assert_eq!(ev[1].kind, LogisticsKind::Battery { callsign: "HAMMER".into(), he: 60, smoke: 0 });
        let back: Vec<LogisticsEventDef> = ron_options().from_str(&ron_options().to_string(&ev).unwrap()).unwrap();
        assert_eq!(back, ev);
    }

    #[test]
    fn stow_classes_follow_the_data() {
        let ds = DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap();
        let class = |id: &str| ds.ammo(id).unwrap().stow_class();
        assert_eq!(class("apfsds_120a"), StowClass::MainGun);
        assert_eq!(class("apds_25"), StowClass::Autocannon);
        assert_eq!(class("atgm_tow"), StowClass::Missile);
        assert_eq!(class("atgm_refleks"), StowClass::MainGun, "gun-launched");
        assert!(ds.logistics.stations.get() >= 1.0);
    }

    /// The scenario list shows names (and the year), so two scenarios with one name are
    /// indistinguishable to the player.
    #[test]
    fn scenario_names_are_unique() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut seen: std::collections::BTreeMap<String, String> = Default::default();
        for id in DataSet::scenario_ids(&root) {
            let name = DataSet::load_scenario(&root, &id).unwrap().name;
            if let Some(other) = seen.insert(name.clone(), id.clone()) {
                panic!("scenarios {other} and {id} are both named {name:?}");
            }
        }
    }
}
