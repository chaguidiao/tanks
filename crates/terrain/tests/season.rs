//! Seasons (TODO H5): water level and ice from the scenario month.

use std::path::PathBuf;

use sim_data::{DataSet, TerrainData};
use terrain::features::{River, RiverProps};
use terrain::mobility::{self, MobilityClass};
use terrain::season::{self, WaterState};
use terrain::{AuthoringPackage, BakedMap, MapManifest, bake};

fn td() -> TerrainData {
    DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap().terrain
}

fn tank(mass_kg: f64) -> MobilityClass {
    MobilityClass {
        id: format!("t{mass_kg}"),
        road_speed: 18.0,
        cross_country_speed: 12.0,
        max_slope: 0.5,
        fording_depth: 1.2,
        foot: false,
        mass_kg,
    }
}

/// 400 m square, a 20 m wide river at y 200, 1.1 m deep (fordable by a 1.2 m class).
fn map(td: &TerrainData) -> BakedMap {
    let m = MapManifest {
        id: "s".into(),
        name: "s".into(),
        width_cells: 100,
        height_cells: 100,
        cell_size_m: 4.0,
        seed: 1,
        recipe: None,
    };
    let mut p = AuthoringPackage::new_flat(m, 100.0);
    p.landcover.data.fill(td.landcover_id("grassland").unwrap());
    p.features.rivers.push(River {
        id: 1,
        points: vec![[0.0, 200.0], [400.0, 200.0]],
        props: RiverProps { width_m: vec![20.0, 20.0], depth_m: vec![1.1, 1.1] },
    });
    let foot = MobilityClass::foot(&td.foot);
    bake(&p, td, &[tank(57_000.0), tank(14_000.0), foot])
}

fn crossable(m: &BakedMap, id: &str) -> bool {
    // The river's centre cells at x 200.
    let s = &m.mobility(id).unwrap().speed;
    let (i, j) = m.elevation.cell_of(200.0, 200.0);
    s.get(i, j) > 0
}

#[test]
fn spring_flood_closes_a_ford_and_late_summer_opens_it() {
    let td = td();
    let base = map(&td);
    assert!(crossable(&base, "t57000"), "1.1 m ford, 1.2 m fording depth");
    let (i, j) = base.elevation.cell_of(200.0, 200.0);
    let d0 = base.water_depth.get(i, j);
    let mut march = base.clone();
    let st = WaterState::for_month(&td, None, 3, None, None).unwrap();
    assert!(st.level > 1.0);
    season::apply(&mut march, &td, st, |_| true);
    assert!((march.water_depth.get(i, j) as f64 - (d0 as f64 * st.level)).abs() < 0.011);
    assert!(!crossable(&march, "t57000"), "March high water is too deep to ford");
    let aug = WaterState::for_month(&td, None, 8, None, None).unwrap();
    assert!(aug.level < 1.0 && aug.ice_cm == 0.0);
}

#[test]
fn ice_carries_by_gold_s_formula() {
    // Gold 1971: P = A h², A = 3.5 kg/cm²: 57 t needs 128 cm, 14 t 63 cm, one soldier 6 cm.
    let td = td();
    let s = &td.seasons;
    assert!((s.ice_needed_cm(57_000.0) - 127.6).abs() < 0.5);
    assert!((s.ice_needed_cm(14_000.0) - 63.2).abs() < 0.5);
    assert!((s.ice_needed_cm(s.foot_load_kg.get()) - 5.9).abs() < 0.1);
    let base = map(&td);
    for (ice, heavy, light, foot) in
        [(5.0, false, false, false), (10.0, false, false, true), (70.0, false, true, true), (130.0, true, true, true)]
    {
        let mut m = base.clone();
        // Deep water (flood) so only ice can carry anyone.
        season::apply(&mut m, &td, WaterState { level: 2.0, ice_cm: ice }, |_| true);
        assert_eq!(crossable(&m, "t57000"), heavy, "{ice} cm");
        assert_eq!(crossable(&m, "t14000"), light, "{ice} cm");
        assert_eq!(crossable(&m, mobility::FOOT_CLASS), foot, "{ice} cm");
        // The sim's runtime cap agrees with the planning raster.
        let (i, j) = m.elevation.cell_of(200.0, 200.0);
        assert_eq!(m.cap_at(&tank(57_000.0), &td, i, j) > 0.0, heavy);
    }
}

#[test]
fn every_climate_has_twelve_sane_months() {
    let td = td();
    assert!(td.seasons.climate(None).is_some());
    for c in &td.seasons.climates {
        assert!(c.water_level.iter().all(|&v| (0.5..=2.0).contains(&v)), "{}", c.id);
        assert!(c.ice_cm.iter().all(|&v| (0.0..=200.0).contains(&v)), "{}", c.id);
    }
}
