//! Tiled, incremental bake (TODO H4): a re-bake that reuses the previous bake's tiles must equal
//! a full bake bit for bit, and recompute only the tiles an edit touches.

use std::path::PathBuf;

use sim_data::{DataSet, TerrainData};
use terrain::bake::{BakeTimes, CANOPY_STEP, TILE};
use terrain::features::{Building, BuildingClass, BuildingProps, Forest, ForestKind, ForestProps};
use terrain::features::{River, RiverProps, Road, RoadClass, RoadProps};
use terrain::mobility::MobilityClass;
use terrain::{AuthoringPackage, BakedMap, MapManifest, bake, noise, rebake};

fn ds() -> DataSet {
    DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
}

fn classes(ds: &DataSet) -> Vec<MobilityClass> {
    terrain::mobility::all_classes(ds).into_iter().take(4).collect()
}

/// 2.4 km square (600 cells, 3 × 3 tiles) of rolling ground with a river, a road over it, a
/// house and a forest stand.
fn package(td: &TerrainData) -> AuthoringPackage {
    let n = 600;
    let m = MapManifest {
        id: "rebake".into(),
        name: "rebake".into(),
        width_cells: n,
        height_cells: n,
        cell_size_m: 4.0,
        seed: 9,
        recipe: None,
    };
    let mut p = AuthoringPackage::new_flat(m, 0.0);
    for j in 0..n {
        for i in 0..n {
            let (x, y) = (i as f64 * 4.0, j as f64 * 4.0);
            let z = 100.0 + 25.0 * noise::fbm(x / 900.0, y / 900.0, 4, 4, 2.0, 0.5) + y * 0.004;
            p.elevation_base.set(i, j, z as f32);
        }
    }
    p.landcover.data.fill(td.landcover_id("grassland").unwrap());
    p.features.rivers.push(River {
        id: 1,
        points: vec![[0.0, 1200.0], [1200.0, 1150.0], [2400.0, 1100.0]],
        props: RiverProps { width_m: vec![12.0; 3], depth_m: vec![2.0; 3] },
    });
    p.features.roads.push(Road {
        id: 2,
        points: vec![[600.0, 0.0], [700.0, 2400.0]],
        props: RoadProps { class: RoadClass::Main, width_m: 7.0 },
    });
    p.features.buildings.push(Building {
        id: 3,
        ring: vec![[1500.0, 1500.0], [1512.0, 1500.0], [1512.0, 1510.0], [1500.0, 1510.0]],
        props: BuildingProps { height_m: 7.0, class: BuildingClass::Masonry },
    });
    p.features.forests.push(Forest {
        id: 4,
        ring: vec![[1800.0, 300.0], [2200.0, 300.0], [2200.0, 700.0], [1800.0, 700.0]],
        props: ForestProps { kind: ForestKind::Coniferous, height_m: 24.0 },
    });
    p
}

#[test]
fn rebake_after_a_brush_stroke_equals_a_full_bake() {
    let ds = ds();
    let cls = classes(&ds);
    let mut p = package(&ds.terrain);
    let first = bake(&p, &ds.terrain, &cls);
    // A brush stroke inside the north-east tile.
    for j in 480..500 {
        for i in 480..500 {
            p.edit_height.set(i, j, 3.0);
        }
    }
    let mut t = BakeTimes::default();
    let inc = rebake(Some(&first), &p, &ds.terrain, &cls, &[], &mut t);
    let full = bake(&p, &ds.terrain, &cls);
    assert_eq!(inc.output_hash(), full.output_hash());
    assert!(inc == full, "incremental and full bakes differ");
    assert_eq!(t.tiles_total, 9);
    assert!(t.mobility_tiles <= 1 && t.contour_tiles <= 1, "{t:?}");
    // Nothing changed: nothing recomputed.
    let mut t2 = BakeTimes::default();
    let again = rebake(Some(&inc), &p, &ds.terrain, &cls, &[], &mut t2);
    assert_eq!((t2.mobility_tiles, t2.contour_tiles), (0, 0));
    assert!(again == full);
}

#[test]
fn rebake_after_a_feature_edit_equals_a_full_bake() {
    // Moving the road changes cells along its whole length, the bridge and the river's banks.
    let ds = ds();
    let cls = classes(&ds);
    let mut p = package(&ds.terrain);
    let first = bake(&p, &ds.terrain, &cls);
    p.features.roads[0].points[1] = [900.0, 2400.0];
    p.features.buildings[0].ring.iter_mut().for_each(|q| q[0] += 30.0);
    let mut t = BakeTimes::default();
    let inc = rebake(Some(&first), &p, &ds.terrain, &cls, &[], &mut t);
    let full = bake(&p, &ds.terrain, &cls);
    assert!(inc == full, "incremental and full bakes differ");
    assert!(t.mobility_tiles > 1 && t.mobility_tiles < 9, "{t:?}");
}

#[test]
fn saved_and_loaded_bakes_are_identical_and_lazy() {
    let ds = ds();
    let cls = classes(&ds);
    let p = package(&ds.terrain);
    let b = bake(&p, &ds.terrain, &cls);
    let dir = std::env::temp_dir().join(format!("tanks-rebake-{}", std::process::id()));
    b.save(&dir).unwrap();
    let l = BakedMap::load(&dir).unwrap();
    assert!(l.mobility.iter().all(|m| !m.speed.is_decoded()), "planning rasters load compressed");
    assert_eq!(l.output_hash(), b.output_hash());
    assert!(l == b);
    // Re-baking from a loaded map reuses its tiles too.
    let mut t = BakeTimes::default();
    let again = rebake(Some(&l), &p, &ds.terrain, &cls, &[], &mut t);
    assert_eq!(t.mobility_tiles, 0);
    assert!(again == b);
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(TILE, 256);
}

#[test]
fn canopy_follows_the_class_and_forest_stands() {
    let ds = ds();
    let td = &ds.terrain;
    let mut p = package(td);
    // An authored canopy override and density on one cell of grassland.
    let mut c = terrain::Grid::new(600, 600, 0u8);
    c.set(100, 100, 12); // 3 m
    p.canopy_height = Some(c);
    let mut d = terrain::Grid::new(600, 600, 255u8);
    d.set(100, 100, 51);
    p.veg_density = Some(d);
    let b = bake(&p, td, &[]);
    let (i, j) = b.elevation.cell_of(2000.0, 500.0);
    assert_eq!(b.canopy.get(i, j) as f64 * CANOPY_STEP, 24.0, "stand height in the stand");
    let grass = b.canopy.get(50, 50) as f64 * CANOPY_STEP;
    assert_eq!(grass, td.landcover(td.landcover_id("grassland").unwrap()).canopy_height_m.get());
    assert_eq!(b.canopy.get(100, 100) as f64 * CANOPY_STEP, 3.0);
    assert_eq!(b.veg_density.get(100, 100), 51);
    assert_eq!(b.veg_density.get(50, 50), 255);
    // Every class height is a whole number of canopy steps, so the raster reproduces it exactly.
    for l in &td.landcover {
        let h = l.canopy_height_m.get();
        assert_eq!((h / CANOPY_STEP).round() * CANOPY_STEP, h, "{}", l.name);
    }
}

#[test]
fn rebake_over_a_live_preview_recomputes_the_touched_tiles() {
    // The editor previews a brush on the baked elevation before re-baking; the preview may equal
    // the new bake's elevation, so the touched rectangle must be recomputed regardless.
    let ds = ds();
    let cls = classes(&ds);
    let mut p = package(&ds.terrain);
    let mut shown = bake(&p, &ds.terrain, &cls);
    for j in 100..120 {
        for i in 100..120 {
            p.edit_height.set(i, j, 2.0);
        }
    }
    let full = bake(&p, &ds.terrain, &cls);
    // Preview wrote exactly the new elevation.
    shown.elevation = full.elevation.clone();
    let mut t = BakeTimes::default();
    let inc = rebake(Some(&shown), &p, &ds.terrain, &cls, &[[100, 100, 120, 120]], &mut t);
    assert!(inc == full);
    assert_eq!(t.mobility_tiles, 1);
}
