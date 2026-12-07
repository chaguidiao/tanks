//! Lakes and railways in the baker (TODO H2, TERRAIN.md §5.2, §5.5).

use std::path::PathBuf;

use sim_data::{DataSet, TerrainData};
use terrain::features::{Features, Lake, LakeProps, RailProps, Railway};
use terrain::{AuthoringPackage, Grid, MapManifest, bake};

fn td() -> TerrainData {
    DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap().terrain
}

fn manifest(n: usize) -> MapManifest {
    MapManifest {
        id: "l".into(),
        name: "l".into(),
        width_cells: n,
        height_cells: n,
        cell_size_m: 4.0,
        seed: 1,
        recipe: None,
    }
}

/// A bowl 6 m deep at (200, 200), radius 120 m, on a 100 m plain.
fn bowl(td: &TerrainData) -> AuthoringPackage {
    let mut p = AuthoringPackage::new_flat(manifest(100), 100.0);
    p.landcover.data.fill(td.landcover_id("grassland").unwrap());
    let w = p.elevation_base.w;
    for j in 0..w {
        for i in 0..w {
            let (x, y) = ((i as f64 + 0.5) * 4.0, (j as f64 + 0.5) * 4.0);
            let r = ((x - 200.0).hypot(y - 200.0) / 120.0).min(1.0);
            p.elevation_base.data[j * w + i] = (100.0 - 6.0 * (1.0 - r * r)) as f32;
        }
    }
    p
}

#[test]
fn a_lake_floods_the_ground_below_its_level_inside_the_shore() {
    let td = td();
    let mut p = bowl(&td);
    let ring: Vec<[f64; 2]> = (0..32)
        .map(|k| {
            let a = k as f64 / 32.0 * std::f64::consts::TAU;
            [200.0 + 110.0 * a.cos(), 200.0 + 110.0 * a.sin()]
        })
        .collect();
    p.features.lakes.push(Lake { id: 1, ring, props: LakeProps { level_m: 98.0 } });
    let b = bake(&p, &td, &[]);
    let water = td.landcover_id("water").unwrap();
    let centre = b.water_depth.get(50, 50);
    assert!((3.9..=4.1).contains(&centre), "4 m deep at the centre: {centre}");
    assert_eq!(b.landcover.get(50, 50), water);
    // The rim (above the level) stays dry; outside the ring stays dry.
    assert_eq!(b.water_depth.get(50 + 26, 50), 0.0, "r = 104 m is above 98 m");
    assert_eq!(b.water_depth.get(5, 5), 0.0);
}

#[test]
fn a_railway_keeps_a_gentle_grade_with_embankments_and_cuttings() {
    let td = td();
    // A 4 km strip with 6 m sine hills and dips along x (wavelength 1.6 km).
    let n = 1000;
    let m = MapManifest { width_cells: n, height_cells: 40, ..manifest(n) };
    let mut p = AuthoringPackage::new_flat(m, 100.0);
    p.landcover = Grid::new(n, 40, td.landcover_id("grassland").unwrap());
    for j in 0..40 {
        for i in 0..n {
            let x = (i as f64 + 0.5) * 4.0;
            p.elevation_base.data[j * n + i] = (100.0 + 6.0 * (x / 1600.0 * std::f64::consts::TAU).sin()) as f32;
        }
    }
    p.features.railways.push(Railway {
        id: 1,
        points: vec![[0.0, 80.0], [4000.0, 80.0]],
        props: RailProps { tracks: 1 },
    });
    let b = bake(&p, &td, &[]);
    let rail = td.landcover_id("rail").unwrap();
    let j = 20;
    assert_eq!(b.landcover.get(500, j), rail);
    // Grade along the line over 40 m steps, away from the map ends.
    let mut worst = 0.0f64;
    for i in (100..890).step_by(10) {
        let g = (b.elevation.z.get(i + 10, j) - b.elevation.z.get(i, j)).abs() as f64 / 40.0;
        worst = worst.max(g);
    }
    // The ground's own grade peaks at 6·2π/1600 = 2.4 %; the line keeps under 2 %.
    assert!(worst < 0.02, "steepest rail grade {:.2} %", worst * 100.0);
    // A cutting at a crest (x = 2.0 km) and an embankment in a dip (x = 2.8 km).
    let ground = |i: usize| p.elevation_base.get(i, j);
    assert!(b.elevation.z.get(500, j) < ground(500) - 1.0, "cutting");
    assert!(b.elevation.z.get(700, j) > ground(700) + 1.0, "embankment");
}

#[test]
fn lakes_and_railways_round_trip_and_change_the_input_hash() {
    let td = td();
    let mut p = bowl(&td);
    let before = p.input_hash();
    p.features.lakes.push(Lake {
        id: 1,
        ring: vec![[100.0, 100.0], [300.0, 100.0], [300.0, 300.0]],
        props: LakeProps { level_m: 98.0 },
    });
    p.features.railways.push(Railway {
        id: 2,
        points: vec![[0.0, 10.0], [400.0, 10.0]],
        props: RailProps { tracks: 2 },
    });
    assert_ne!(p.input_hash(), before);
    let dir = std::env::temp_dir().join(format!("tanks-lakes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    p.features.save(&dir).unwrap();
    let back = Features::load(&dir).unwrap();
    assert_eq!(back.lakes, p.features.lakes);
    assert_eq!(back.railways, p.features.railways);
    assert_eq!(back.next_id(), 3);
    std::fs::remove_dir_all(&dir).ok();
}
