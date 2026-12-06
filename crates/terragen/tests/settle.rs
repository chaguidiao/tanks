//! Settlement polygon (TODO J14): the terrain editor re-fills a drawn area with streets and
//! blocks; what lies outside the polygon is untouched; the fill is deterministic.

use std::path::PathBuf;

use sim_data::DataSet;
use terragen::{GenParams, settle, workflow};
use terrain::features::RoadClass;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[test]
fn a_polygon_is_filled_with_streets_and_blocks_and_only_inside() {
    let data = data_dir();
    let ds = DataSet::load(&data).unwrap();
    let (r, text) = workflow::load_recipe(&data, "rolling-farmland").unwrap();
    let p = GenParams { id: "t", name: "t", seed: 7, size_m: 3200.0, cell_m: 4.0 };
    let base = terragen::generate(&r, Some(text), &p, &ds.terrain, |_| {});
    let ring = [[1200.0, 1200.0], [1800.0, 1150.0], [1850.0, 1700.0], [1250.0, 1750.0]];
    let (mut a, mut b) = (base.clone(), base.clone());
    let sa = settle::settle(&mut a, &ring, &ds.terrain, 1).expect("filled");
    let sb = settle::settle(&mut b, &ring, &ds.terrain, 1).expect("filled");
    assert_eq!(sa, sb);
    assert_eq!(a.input_hash(), b.input_hash(), "deterministic");
    assert!(sa.streets >= 8 && sa.buildings >= 50, "{sa:?}");
    let new_streets = a.features.roads.iter().filter(|r| r.props.class == RoadClass::Street).count();
    assert!(new_streets >= sa.streets);
    // Streets lie inside the polygon's bounding box.
    for r in a.features.roads.iter().filter(|r| r.props.class == RoadClass::Street) {
        for q in &r.points {
            assert!((1150.0..=1850.0).contains(&q[0]) && (1100.0..=1800.0).contains(&q[1]), "{q:?}");
        }
    }
    // A second fill replaces the first instead of piling up.
    let again = settle::settle(&mut a, &ring, &ds.terrain, 1).expect("filled");
    assert!(again.removed_buildings > 0 && again.removed_streets > 0);
    let after = a.features.roads.iter().filter(|r| r.props.class == RoadClass::Street).count();
    assert_eq!(after, new_streets);
    assert!(settle::settle(&mut a, &ring[..2], &ds.terrain, 1).is_none(), "needs three points");
}
