//! An imported real-world map plays a quick battle (TODO H1 exit): the synthetic import fixture
//! of `crates/terragen/tests/fixtures/import/` (a 4 km square, DEM + OSM + land cover +
//! canopy) is imported and baked, every mission generates on it despite the short distances,
//! and the battles run in the sim.

use std::path::PathBuf;
use std::sync::Arc;

use sim_data::{AutoForce, BattleMission, BattleParams, DataSet, MapRef, Mix, PlatoonPick, Strength};
use terragen::import::{ImportSpec, ImportTables, import};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[test]
fn an_imported_map_plays_every_quick_battle_mission() {
    let ds = Arc::new(DataSet::load(&root()).unwrap());
    let fx = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../terragen/tests/fixtures/import");
    let mut spec =
        ImportSpec::new("import-fixture", [312_000.0, 5_615_000.0, 316_000.0, 5_619_000.0], vec![fx.join("dem.tif")]);
    spec.osm = Some(fx.join("area.osm"));
    spec.landcover = vec![fx.join("worldcover.tif")];
    spec.class_map = ImportTables::load(&root()).unwrap().worldcover;
    spec.canopy = vec![fx.join("canopy.tif")];
    let (pkg, _) = import(&spec, &ds.terrain).unwrap();
    let classes = terrain::mobility::all_classes(&ds);
    let map = Arc::new(terrain::bake(&pkg, &ds.terrain, &classes));
    let mref = MapRef { id: "import-fixture".into(), recipe: String::new(), seed: 0, size_m: 4000.0 };
    for mission in BattleMission::ALL {
        let mut p = BattleParams::example();
        p.map = mref.clone();
        p.mission = mission;
        p.seed = 1;
        p.year = 1987;
        p.player.platoons = vec![
            PlatoonPick { template: "tank".into(), vehicle: None, count: None, crew: None },
            PlatoonPick { template: "mech".into(), vehicle: None, count: None, crew: None },
        ];
        p.enemy.auto = Some(AutoForce {
            strength: Strength::Doctrinal,
            mix: Mix::Combined,
            tank: None,
            mech: None,
            scale_pct: None,
        });
        let s = battlegen::generate(&p, &ds, &map).unwrap_or_else(|e| panic!("{mission:?}: {e}"));
        assert!(sim_data::scenario_problems(&s, &ds).is_empty(), "{mission:?}");
        let obj = s.objectives[0].centre;
        for side in &s.sides {
            for u in side.units.iter().filter(|u| u.squad.is_none()) {
                let speed = &map.mobility(&u.vehicle).unwrap().speed;
                assert!(battlegen::site::standable(&map, speed, u.position), "{mission:?} {}", u.callsign);
                let d = ((u.position[0] - obj[0]).powi(2) + (u.position[1] - obj[1]).powi(2)).sqrt();
                assert!(d < 2600.0, "{mission:?}: {} starts {d:.0} m out, on a 4 km map", u.callsign);
            }
        }
        let mut sim = sim::Sim::new(&s, ds.clone(), map.clone()).unwrap();
        for _ in 0..(60 * sim::TICK_HZ) {
            sim.step();
        }
    }
}
