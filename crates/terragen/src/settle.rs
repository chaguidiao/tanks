//! Settlement polygon (TODO J14; TERRAIN.md §4): re-fill a drawn area with streets and blocks by
//! running the town stage (`town::layout`) around the polygon's centre and keeping what lies
//! inside it. Terrain editor entry point; the generator is untouched.

use sim_data::TerrainData;
use terrain::features::RoadClass;
use terrain::{AuthoringPackage, Vec2};

use crate::recipe::TownParams;
use crate::{stage_seed, town};

/// What a fill did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleSummary {
    pub streets: usize,
    pub buildings: usize,
    pub removed_buildings: usize,
    pub removed_streets: usize,
}

/// Street lattice and zones for a settlement of this size: the market-town recipe's proportions
/// (`data/recipes/market-town.ron`) scaled to the polygon's radius.
pub fn params_for(radius_m: f64) -> TownParams {
    let k = radius_m / 600.0;
    TownParams {
        radius_m,
        core_radius_m: (230.0 * k).max(60.0),
        block_m: (85.0 * k).clamp(55.0, 110.0),
        core_jitter_m: 12.0 * k.min(1.0),
        core_street_m: 7.0,
        street_m: 9.0,
        highrise_sector_deg: 70.0,
        industrial_sector_deg: 60.0,
    }
}

fn inside(p: Vec2, ring: &[Vec2]) -> bool {
    let mut c = false;
    for k in 0..ring.len() {
        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            c = !c;
        }
    }
    c
}

fn centroid(pts: &[Vec2]) -> Vec2 {
    let n = pts.len() as f64;
    [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n]
}

/// Remove what lies in `ring` (buildings by their centre, street-class roads wholly inside) and
/// fill it with a town layout: land cover `town`, streets, buildings. `None` if the polygon is
/// too small (under 3 points, or under 100 m across).
pub fn settle(pkg: &mut AuthoringPackage, ring: &[Vec2], td: &TerrainData, seed: u64) -> Option<SettleSummary> {
    if ring.len() < 3 {
        return None;
    }
    let c = centroid(ring);
    let radius = ring.iter().map(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt()).fold(0.0, f64::max);
    if radius < 50.0 {
        return None;
    }
    let size = pkg.manifest.width_cells as f64 * pkg.manifest.cell_size_m;
    let hf = pkg.edited_elevation();
    let mut plan =
        town::layout(c, &params_for(radius), &hf, &pkg.landcover, &pkg.features.rivers, td, stage_seed(seed, 10));
    // Keep what the polygon holds.
    plan.quads.retain(|q| inside(centroid(q), ring));
    plan.blocks.retain(|b| inside(centroid(&b.ring), ring));
    let mut kept = Vec::new();
    for (pts, w) in std::mem::take(&mut plan.streets) {
        let mut run: Vec<Vec2> = Vec::new();
        for p in pts {
            if inside(p, ring) {
                run.push(p);
            } else {
                if run.len() >= 2 {
                    kept.push((std::mem::take(&mut run), w));
                }
                run.clear();
            }
        }
        if run.len() >= 2 {
            kept.push((run, w));
        }
    }
    plan.streets = kept;
    plan.gates.clear();
    // Clear the area.
    let (b0, r0) = (pkg.features.buildings.len(), pkg.features.roads.len());
    pkg.features.buildings.retain(|b| !inside(centroid(&b.ring), ring));
    pkg.features.roads.retain(|r| !(r.props.class == RoadClass::Street && r.points.iter().all(|p| inside(*p, ring))));
    let (removed_buildings, removed_streets) = (b0 - pkg.features.buildings.len(), r0 - pkg.features.roads.len());
    // Fill it.
    town::stamp(&mut pkg.landcover, &plan, pkg.manifest.cell_size_m, td);
    let first = pkg.features.next_id();
    let streets = town::streets(&plan, first);
    let n_streets = streets.len();
    pkg.features.roads.extend(streets);
    let routed: Vec<_> = pkg.features.roads.iter().filter(|r| r.props.class != RoadClass::Street).cloned().collect();
    let first = pkg.features.next_id();
    let buildings = town::buildings(&plan, &routed, &pkg.features.rivers, size, stage_seed(seed, 11), first);
    let n_buildings = buildings.len();
    pkg.features.buildings.extend(buildings);
    Some(SettleSummary { streets: n_streets, buildings: n_buildings, removed_buildings, removed_streets })
}
