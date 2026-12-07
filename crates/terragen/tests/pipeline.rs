//! End-to-end: generate → save/load authoring → bake → save/load baked, on a small map.

use std::path::PathBuf;

use sim_data::DataSet;
use terragen::{GenParams, workflow};
use terrain::{AuthoringPackage, BakedMap, bake};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn small(seed: u64) -> (DataSet, AuthoringPackage) {
    let data = data_dir();
    let ds = DataSet::load(&data).unwrap();
    let (recipe, text) = workflow::load_recipe(&data, "mixed-test").unwrap();
    let p = GenParams { id: "t", name: "t", seed, size_m: 1600.0, cell_m: 4.0 };
    let pkg = terragen::generate(&recipe, Some(text), &p, &ds.terrain, |_| {});
    (ds, pkg)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tanks-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn generation_is_deterministic_and_seed_dependent() {
    let (_, a) = small(7);
    let (_, b) = small(7);
    let (_, c) = small(8);
    assert_eq!(a.input_hash(), b.input_hash());
    assert_ne!(a.input_hash(), c.input_hash());
}

#[test]
fn authoring_package_round_trips() {
    let (_, pkg) = small(3);
    let dir = scratch("authoring");
    pkg.save(&dir).unwrap();
    let back = AuthoringPackage::load(&dir).unwrap();
    assert_eq!(back.manifest, pkg.manifest);
    assert!(back.elevation_base == pkg.elevation_base, "elevation_base");
    assert!(back.edit_height == pkg.edit_height, "edit_height");
    assert!(back.landcover == pkg.landcover, "landcover");
    assert!(back.soil == pkg.soil, "soil");
    assert!(back.moisture == pkg.moisture, "moisture");
    assert_eq!(back.features.rivers, pkg.features.rivers);
    assert_eq!(back.features.roads, pkg.features.roads);
    assert_eq!(back.input_hash(), pkg.input_hash());
    assert_eq!(back, pkg);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bake_is_deterministic_and_round_trips() {
    let (ds, pkg) = small(5);
    let classes = workflow::mobility_classes(&ds);
    let b1 = bake(&pkg, &ds.terrain, &classes);
    let b2 = bake(&pkg, &ds.terrain, &classes);
    assert_eq!(b1.output_hash(), b2.output_hash());
    let dir = scratch("baked");
    b1.save(&dir).unwrap();
    let back = BakedMap::load(&dir).unwrap();
    assert_eq!(back.output_hash(), b1.output_hash());
    assert_eq!(back.elevation, b1.elevation);
    assert_eq!(back.building_id, b1.building_id);
    assert_eq!(back.buildings, b1.buildings);
    assert_eq!(back, b1, "a loaded bake equals the fresh one");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rivers_flow_downhill_and_carve_water() {
    let (ds, pkg) = small(11);
    assert!(!pkg.features.rivers.is_empty(), "test map should have rivers");
    let baked = bake(&pkg, &ds.terrain, &[]);
    for r in &pkg.features.rivers {
        // Ends on the map edge or on another river (junction).
        let end = *r.points.last().unwrap();
        let size = pkg.manifest.width_m();
        let on_edge = end[0] < 8.0 || end[1] < 8.0 || end[0] > size - 8.0 || end[1] > size - 8.0;
        let joins = pkg.features.rivers.iter().any(|o| {
            o.id != r.id && o.points.iter().any(|p| (p[0] - end[0]).abs() < 6.0 && (p[1] - end[1]).abs() < 6.0)
        });
        assert!(on_edge || joins, "river {} ends inland at {end:?}", r.id);
    }
    let wet = baked.water_depth.data.iter().filter(|&&d| d > 0.2).count();
    assert!(wet > 50, "carved channels hold water ({wet} cells)");
}

#[test]
fn villages_get_building_footprints_that_block_movement() {
    let (ds, pkg) = small(5);
    let n = pkg.features.buildings.len();
    eprintln!("buildings {n}, roads {}", pkg.features.roads.len());
    assert!(n > 10, "villages should be built up ({n} buildings)");
    let baked = bake(&pkg, &ds.terrain, &workflow::mobility_classes(&ds));
    let b = &pkg.features.buildings[0];
    let c = [b.ring.iter().map(|p| p[0]).sum::<f64>() / 4.0, b.ring.iter().map(|p| p[1]).sum::<f64>() / 4.0];
    let (i, j) = baked.elevation.cell_of(c[0], c[1]);
    assert!(baked.building_height_at(i, j) > 4.0);
    assert_eq!(baked.mobility[0].speed.get(i, j), 0, "buildings are no-go");
}

/// TODO H9 exit: a foot route through a generated village ends inside a building.
#[test]
fn foot_routes_enter_village_buildings_through_entrances() {
    use terrain::mobility::FOOT_CLASS;
    use terrain::path::Pathfinder;
    let (ds, pkg) = small(5);
    let baked = bake(&pkg, &ds.terrain, &workflow::mobility_classes(&ds));
    let foot = &baked.mobility(FOOT_CLASS).expect("foot raster").speed;
    let cell = baked.manifest.cell_size_m;
    let enterable: Vec<_> = baked.buildings.iter().filter(|b| !b.entrances.is_empty()).collect();
    assert!(
        enterable.len() * 10 >= baked.buildings.len() * 9,
        "most village houses can be entered ({} of {})",
        enterable.len(),
        baked.buildings.len()
    );
    let mut pf = Pathfinder::new();
    let mut entered = 0;
    for b in enterable.iter().step_by(enterable.len().div_ceil(12).max(1)) {
        let goal = baked.building_goal(b.id).expect("enterable building has an open cell");
        // Start 60 m away on open ground (any passable cell near there).
        let start = [b.centroid[0] as f64 + 60.0, b.centroid[1] as f64];
        let Some(route) = pf.find(foot, cell, start, goal) else { continue };
        let end = *route.last().unwrap();
        assert_eq!(baked.building_at(end[0], end[1]).map(|x| x.id), Some(b.id));
        entered += 1;
    }
    assert!(entered >= 6, "foot routes reached {entered} buildings");
}

fn manifest(recipe: Option<&str>, seed: u64) -> terrain::MapManifest {
    terrain::MapManifest {
        id: "m".into(),
        name: "m".into(),
        width_cells: 2000,
        height_cells: 2000,
        cell_size_m: 4.0,
        seed,
        recipe: recipe.map(str::to_owned),
    }
}

fn map_ref(recipe: &str, seed: u64, size_m: f64) -> sim_data::MapRef {
    sim_data::MapRef { id: "m".into(), recipe: recipe.into(), seed, size_m }
}

#[test]
fn an_existing_map_made_from_another_seed_or_recipe_is_reported() {
    let want = map_ref("wooded-uplands", 7, 8000.0);
    assert_eq!(workflow::map_mismatch(&manifest(Some("wooded-uplands"), 7), &want), None);
    let seed = workflow::map_mismatch(&manifest(Some("wooded-uplands"), 42), &want).unwrap();
    assert!(seed.contains("seed 42") && seed.contains("scenario: 7"), "{seed}");
    let recipe = workflow::map_mismatch(&manifest(Some("rolling-farmland"), 7), &want).unwrap();
    assert!(recipe.contains("rolling-farmland") && recipe.contains("wooded-uplands"), "{recipe}");
    let size = workflow::map_mismatch(&manifest(Some("wooded-uplands"), 7), &map_ref("wooded-uplands", 7, 4000.0));
    assert!(size.unwrap().contains("size 8000"));
}

#[test]
fn imported_maps_without_a_recipe_are_not_compared() {
    assert_eq!(workflow::map_mismatch(&manifest(None, 1), &map_ref("wooded-uplands", 7, 8000.0)), None);
}

/// Scenarios that share a map id must ask for the same map: `ensure_map` generates it from the
/// first scenario that runs, so a disagreement makes the terrain depend on play order. The shipped
/// maps are also generated by `tools/package.sh`, which must use the same recipe and seed.
#[test]
fn scenarios_sharing_a_map_agree_with_each_other_and_with_the_packager() {
    let data = data_dir();
    let mut maps: std::collections::BTreeMap<String, (String, sim_data::MapRef)> = Default::default();
    for id in DataSet::scenario_ids(&data) {
        let def = DataSet::load_scenario(&data, &id).unwrap();
        match maps.get(&def.map.id) {
            None => {
                maps.insert(def.map.id.clone(), (id, def.map));
            }
            Some((first, m)) => {
                let same = (&m.recipe, m.seed, m.size_m) == (&def.map.recipe, def.map.seed, def.map.size_m);
                assert!(same, "scenario {id} and {first} name different maps called '{}'", m.id);
            }
        }
    }
    let script = std::fs::read_to_string(data.join("../tools/package.sh")).unwrap();
    for (id, (first, m)) in &maps {
        let line = format!("gen --recipe {} --seed {} --id {id}", m.recipe, m.seed);
        assert!(script.contains(&line), "tools/package.sh does not generate '{id}' as {first} expects: {line}");
    }
}

/// D7: the generator marks fords on shallow reaches with gentle banks, away from road crossings,
/// and the baked water there is no deeper than the marked depth.
#[test]
fn generated_fords_are_shallow_and_marked_at_their_depth() {
    let data = data_dir();
    let ds = DataSet::load(&data).unwrap();
    let (recipe, text) = workflow::load_recipe(&data, "rolling-farmland").unwrap();
    let p = GenParams { id: "f", name: "f", seed: 42, size_m: 8000.0, cell_m: 4.0 };
    let pkg = terragen::generate(&recipe, Some(text), &p, &ds.terrain, |_| {});
    let fords = &pkg.features.fords;
    assert!(!fords.is_empty(), "the demo map has fords");
    let b = bake(&pkg, &ds.terrain, &[]);
    for f in fords {
        assert!(f.props.depth_m <= 1.0, "{f:?}");
        let (i, j) = b.elevation.cell_of(f.at[0], f.at[1]);
        let d = b.water_depth.get(i, j);
        assert!(d > 0.0 && d <= f.props.depth_m + 1e-3, "water {d} at {f:?}");
        for r in &pkg.features.roads {
            let near = r.points.iter().any(|q| (q[0] - f.at[0]).hypot(q[1] - f.at[1]) < 100.0);
            assert!(!near, "a ford is not on a road: {f:?}");
        }
    }
    let ids: std::collections::BTreeSet<u32> = fords.iter().map(|f| f.id).collect();
    assert_eq!(ids.len(), fords.len(), "unique ids");
}

/// H2: the `river-valley` recipe runs every stage (stamps, lakes, hedgerows, rail); the result is
/// deterministic and passes the stage 7 checks.
#[test]
fn river_valley_has_lakes_hedgerows_and_a_railway_and_validates() {
    let data = data_dir();
    let ds = DataSet::load(&data).unwrap();
    let (recipe, text) = workflow::load_recipe(&data, "river-valley").unwrap();
    let p = GenParams { id: "v", name: "v", seed: 42, size_m: 8000.0, cell_m: 4.0 };
    let pkg = terragen::generate(&recipe, Some(text.clone()), &p, &ds.terrain, |_| {});
    let again = terragen::generate(&recipe, Some(text), &p, &ds.terrain, |_| {});
    assert_eq!(pkg.input_hash(), again.input_hash(), "deterministic");
    let f = &pkg.features;
    assert!(!f.lakes.is_empty() && f.lakes.len() <= 7, "lakes {}", f.lakes.len());
    assert_eq!(f.railways.len(), 1);
    // AS7: two power lines on straight spans no longer than the recipe's span, inside the map.
    assert_eq!(f.power_lines.len(), 2);
    for l in &f.power_lines {
        assert!(l.points.len() > 10);
        for s in l.points.windows(2) {
            let d = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
            assert!(d <= 350.0 + 1e-6 && d > 1.0, "span {d}");
        }
        assert!(l.points.iter().all(|p| (0.0..=8000.0).contains(&p[0]) && (0.0..=8000.0).contains(&p[1])));
    }
    let hedge = ds.terrain.landcover_id("hedgerow").unwrap();
    let share = pkg.landcover.data.iter().filter(|&&c| c == hedge).count() as f64 / pkg.landcover.data.len() as f64;
    assert!((0.005..0.08).contains(&share), "hedgerow share {share}");
    let classes = workflow::mobility_classes(&ds);
    let b = bake(&pkg, &ds.terrain, &classes);
    let report = terragen::validate::check(&pkg, &b, None);
    assert!(report.ok(), "{:#?}", report.failed().collect::<Vec<_>>());
    // Lakes hold water; no building stands in one.
    let water = ds.terrain.landcover_id("water").unwrap();
    assert!(b.landcover.data.iter().filter(|&&c| c == water).count() > 1000);
    for bd in &f.buildings {
        let (i, j) = b.elevation.cell_of(bd.ring[0][0], bd.ring[0][1]);
        assert!(b.water_depth.get(i, j) < 0.3, "building {} in water", bd.id);
    }
}

/// H2: the v1 recipes do not use the H2 stages, so they keep their maps; they pass the checks.
#[test]
fn v1_recipes_validate() {
    let data = data_dir();
    let ds = DataSet::load(&data).unwrap();
    let classes = workflow::mobility_classes(&ds);
    for (preset, seed) in [("rolling-farmland", 42), ("wooded-uplands", 7)] {
        let (recipe, text) = workflow::load_recipe(&data, preset).unwrap();
        assert!(recipe.stamps.is_none() && recipe.lakes.is_none() && recipe.rail.is_none() && recipe.power.is_none());
        assert_eq!(recipe.cover.hedgerow_share, 0.0);
        let p = GenParams { id: "v", name: "v", seed, size_m: 8000.0, cell_m: 4.0 };
        let pkg = terragen::generate(&recipe, Some(text), &p, &ds.terrain, |_| {});
        let b = bake(&pkg, &ds.terrain, &classes);
        let report = terragen::validate::check(&pkg, &b, None);
        assert!(report.ok(), "{preset}: {:#?}", report.failed().collect::<Vec<_>>());
    }
}
