//! Fords (TODO D7, TERRAIN.md §5.2): a marked crossing point keeps the river at most its depth,
//! and a track over it runs through the water instead of on a bridge deck.

use std::path::PathBuf;

use sim_data::{DataSet, TerrainData};
use terrain::features::{Features, Ford, FordBottom, FordProps, River, RiverProps, Road, RoadClass, RoadProps};
use terrain::mobility::MobilityClass;
use terrain::{AuthoringPackage, BakedMap, MapManifest, bake};

fn td() -> TerrainData {
    DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap().terrain
}

fn class(id: &str, fording_depth: f64) -> MobilityClass {
    MobilityClass {
        id: id.into(),
        road_speed: 18.0,
        cross_country_speed: 12.0,
        max_slope: 0.5,
        fording_depth,
        foot: false,
        mass_kg: 40_000.0,
    }
}

/// 400 m square, a 20 m wide, 1.5 m deep river west to east at y 200, a track north to south at
/// x 100 and (with `ford`) a ford 0.8 m deep where they cross.
fn package(td: &TerrainData, ford: bool) -> AuthoringPackage {
    let m = MapManifest {
        id: "f".into(),
        name: "f".into(),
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
        props: RiverProps { width_m: vec![20.0, 20.0], depth_m: vec![1.5, 1.5] },
    });
    p.features.roads.push(Road {
        id: 2,
        points: vec![[100.0, 0.0], [100.0, 400.0]],
        props: RoadProps { class: RoadClass::Track, width_m: 4.0 },
    });
    if ford {
        p.features.fords.push(Ford {
            id: 3,
            at: [100.0, 200.0],
            props: FordProps { depth_m: 0.8, bottom: FordBottom::Gravel },
        });
    }
    p
}

fn map(td: &TerrainData, ford: bool) -> BakedMap {
    bake(&package(td, ford), td, &[class("deep", 1.2), class("shallow", 0.5)])
}

fn crossing_cells(b: &BakedMap) -> Vec<usize> {
    let w = b.water_depth.w;
    (0..b.water_depth.h).map(|j| j * w + 25).filter(|&k| b.water_depth.data[k] > 0.0).collect()
}

#[test]
fn without_a_ford_the_track_crosses_on_a_bridge() {
    let td = td();
    let b = map(&td, false);
    assert_eq!(b.bridges.len(), 1);
}

#[test]
fn a_ford_keeps_the_water_shallow_and_the_track_in_it() {
    let td = td();
    let b = map(&td, true);
    assert!(b.bridges.is_empty(), "a track through a ford has no deck: {:?}", b.bridges);
    let cells = crossing_cells(&b);
    assert!(!cells.is_empty(), "the track crosses water");
    assert!(cells.iter().all(|&k| b.water_depth.data[k] <= 0.8 + 1e-4), "ford depth holds");
    // Away from the ford the river keeps its depth.
    let w = b.water_depth.w;
    let far = 50 * w + 75;
    assert!(b.water_depth.data[far] > 1.4, "{}", b.water_depth.data[far]);
    // A class that fords 1.2 m crosses at the ford; one that fords 0.5 m does not.
    let deep = &b.mobility("deep").unwrap().speed;
    let shallow = &b.mobility("shallow").unwrap().speed;
    assert!(cells.iter().all(|&k| deep.data[k] > 0));
    assert!(cells.iter().all(|&k| shallow.data[k] == 0));
    assert_eq!(b.features.fords.len(), 1, "the baked map carries the fords for the map display");
}

#[test]
fn fords_round_trip_through_geojson_and_change_the_input_hash() {
    let td = td();
    let p = package(&td, true);
    let dir = std::env::temp_dir().join(format!("tanks-fords-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    p.features.save(&dir).unwrap();
    let back = Features::load(&dir).unwrap();
    assert_eq!(back.fords, p.features.fords);
    // Saving without fords removes the file.
    let mut none = p.features.clone();
    none.fords.clear();
    none.save(&dir).unwrap();
    assert!(Features::load(&dir).unwrap().fords.is_empty());
    std::fs::remove_dir_all(&dir).ok();
    assert_ne!(p.input_hash(), package(&td, false).input_hash());
}
