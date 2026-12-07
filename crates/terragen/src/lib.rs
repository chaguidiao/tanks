//! Procedural terrain generation (TERRAIN.md §3). Output is an authoring package, the same
//! format the editor and importers write. No graphics dependencies.
//!
//! Every stage is deterministic and seeded from its own stream (`stage_seed`). Randomness is
//! hash-based (position-keyed), so per-pixel work can run on threads without changing results.
//!
//! Implemented: 1 landform, 2 flow routing + stream-power/thermal erosion, 3 rivers, lakes and
//! fords, 4 landform stamps (swells, basins, gullies, quarries), 5 moisture/soil/land cover with
//! field parcels and hedgerows, 6 villages + road network + building footprints + a railway,
//! 6c one market town with streets and blocks, 7 validation (`validate`). Stamps, lakes,
//! hedgerows and rail run only when the recipe asks for them.

pub mod cover;
pub mod hydro;
pub mod import;
pub mod lakes;
pub mod landform;
pub mod power;
pub mod rail;
pub mod recipe;
pub mod rivers;
pub mod roads;
pub mod settle;
pub mod stamps;
pub mod town;
pub mod validate;
pub mod workflow;

use sim_data::TerrainData;
use terrain::{AuthoringPackage, Grid, MapManifest};

pub use recipe::Recipe;

/// Independent seed per generation stage.
pub fn stage_seed(seed: u64, stage: u64) -> u64 {
    terrain::noise::hash_u64(seed ^ terrain::noise::hash_u64(stage.wrapping_mul(0x9e37_79b9_7f4a_7c15)))
}

/// Evaluate `f(i, j)` for every cell on worker threads. Each thread writes a disjoint band of
/// rows, so the result does not depend on scheduling.
pub fn par_grid<T: Copy + Default + Send>(w: usize, h: usize, f: impl Fn(usize, usize) -> T + Sync) -> Grid<T> {
    let mut data = vec![T::default(); w * h];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
    let rows_per = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (band, chunk) in data.chunks_mut(rows_per * w).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (k, v) in chunk.iter_mut().enumerate() {
                    let idx = band * rows_per * w + k;
                    *v = f(idx % w, idx / w);
                }
            });
        }
    });
    Grid::from_vec(w, h, data)
}

pub struct GenParams<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub seed: u64,
    pub size_m: f64,
    pub cell_m: f64,
}

/// Run all stages. `progress` receives a short stage label before each stage.
pub fn generate(
    recipe: &Recipe,
    recipe_ron: Option<String>,
    p: &GenParams,
    td: &TerrainData,
    mut progress: impl FnMut(&str),
) -> AuthoringPackage {
    let n = libm::round(p.size_m / p.cell_m) as usize;
    let manifest = MapManifest {
        id: p.id.to_owned(),
        name: p.name.to_owned(),
        width_cells: n,
        height_cells: n,
        cell_size_m: p.cell_m,
        seed: p.seed,
        recipe: Some(recipe.preset.clone()),
    };
    progress("landform");
    let mut hf = landform::generate(&recipe.landform, stage_seed(p.seed, 1), n, p.cell_m);
    progress("erosion");
    if let Some(sp) = &recipe.stamps {
        stamps::apply_before_erosion(&mut hf, sp, stage_seed(p.seed, 12));
    }
    hydro::erode(&mut hf, &recipe.erosion);
    if let Some(sp) = &recipe.stamps {
        progress("stamps");
        stamps::apply(&mut hf, sp, stage_seed(p.seed, 12));
    }
    progress("hydrology");
    let flow = hydro::Flow::compute(&hf);
    progress("rivers");
    let mut features = terrain::Features { rivers: rivers::extract(&hf, &flow, &recipe.rivers), ..Default::default() };
    if let Some(lp) = &recipe.lakes {
        let first = features.next_id();
        features.lakes = lakes::extract(&hf, &flow, lp, first);
    }
    progress("cover");
    let cover = cover::generate(&hf, &flow, &features.rivers, &recipe.cover, td, stage_seed(p.seed, 5));
    progress("roads");
    let mut landcover = cover.landcover;
    if !features.lakes.is_empty() {
        let water = td.landcover_id("water").expect("landcover class 'water'");
        lakes::stamp(&mut landcover, &hf, &features.lakes, water);
    }
    let town = recipe.roads.town.as_ref().map(|tp| {
        let c = town::place(&hf, &landcover, &features.rivers, tp, td, stage_seed(p.seed, 9));
        town::layout(c, tp, &hf, &landcover, &features.rivers, td, stage_seed(p.seed, 10))
    });
    if let Some(t) = &town {
        town::stamp(&mut landcover, t, p.cell_m, td);
    }
    let hub = town.as_ref().map(|t| (t.centre, t.p.radius_m));
    let villages = roads::place_villages(&hf, &flow, &landcover, &recipe.roads, td, stage_seed(p.seed, 6), hub);
    roads::stamp_villages(&mut landcover, &villages, p.cell_m, td, stage_seed(p.seed, 7));
    features.roads = roads::build_network(
        &hf,
        &landcover,
        &features.rivers,
        &villages,
        &recipe.roads,
        td,
        features.next_id(),
        hub.map(|h| h.0),
    );
    if let Some(t) = &town {
        let next = features.next_id();
        let routed = std::mem::take(&mut features.roads);
        features.roads = town::connect(routed, t, next);
        let first = features.next_id();
        features.roads.extend(town::streets(t, first));
    }
    features.buildings = roads::generate_buildings(
        &villages,
        &features.roads,
        &features.rivers,
        p.size_m,
        stage_seed(p.seed, 8),
        features.next_id(),
    );
    if let Some(t) = &town {
        let routed: Vec<_> =
            features.roads.iter().filter(|r| r.props.class != terrain::features::RoadClass::Street).cloned().collect();
        let first = features.next_id();
        features.buildings.extend(town::buildings(
            t,
            &routed,
            &features.rivers,
            p.size_m,
            stage_seed(p.seed, 11),
            first,
        ));
    }
    if !features.lakes.is_empty() {
        // No buildings in a lake.
        let water = td.landcover_id("water").expect("landcover class 'water'");
        features.buildings.retain(|b| {
            b.ring.iter().all(|q| {
                let (i, j) = hf.cell_of(q[0], q[1]);
                landcover.get(i, j) != water
            })
        });
    }
    if let Some(rp) = &recipe.rail {
        progress("rail");
        let id = features.next_id();
        if let Some(r) = rail::route(&hf, &landcover, &features.rivers, rp, td, stage_seed(p.seed, 13), id) {
            rail::clear_buildings(&mut features.buildings, &r);
            features.railways.push(r);
        }
    }
    if let Some(pp) = &recipe.power {
        progress("power lines");
        let first = features.next_id();
        features.power_lines = power::route(&hf, &landcover, pp, td, stage_seed(p.seed, 14), first);
    }
    let first = features.next_id();
    features.fords = rivers::place_fords(&hf, &features.rivers, &features.roads, &cover.soil, td, first);
    let mut pkg = AuthoringPackage::new_flat(manifest, 0.0);
    pkg.recipe_ron = recipe_ron;
    pkg.elevation_base = hf.z;
    pkg.landcover = landcover;
    pkg.soil = cover.soil;
    pkg.moisture = cover.moisture;
    pkg.features = features;
    pkg
}
