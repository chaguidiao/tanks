//! Railway (TERRAIN.md §3 stage 6, §5.5): one line between two opposite map edges, routed over a
//! grid that punishes grade far more than a road's router (a main line keeps to about 1–2 %),
//! keeps out of towns and lakes and crosses rivers rarely. The baker grades the formation, so
//! the line runs on embankments and in cuttings. Buildings on the line are removed.

use sim_data::TerrainData;
use terrain::features::{Building, RailProps, Railway, River};
use terrain::path::Pathfinder;
use terrain::{Grid, Heightfield, Vec2, noise, raster};

use crate::recipe::RailParams;

const COARSE: usize = 4;

pub fn route(
    hf: &Heightfield,
    landcover: &Grid<u8>,
    rivers: &[River],
    p: &RailParams,
    td: &TerrainData,
    seed: u64,
    id: u32,
) -> Option<Railway> {
    let cell = hf.cell * COARSE as f64;
    let (w, h) = (hf.z.w / COARSE, hf.z.h / COARSE);
    let size = hf.z.w as f64 * hf.cell;
    let mut river = Grid::new(w, h, false);
    for r in rivers {
        let half = r.props.width_m.iter().copied().fold(0.0f32, f32::max) as f64 / 2.0 + cell * 0.5;
        raster::near_polyline(&r.points, half, cell, w, h, |i, j, _, _| river.set(i, j, true));
    }
    let mut speed = Grid::new(w, h, 1u8);
    for j in 0..h {
        for i in 0..w {
            let (x, y) = ((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell);
            let (gx, gy) = hf.gradient(x, y);
            let s = gx.hypot(gy);
            let lc = td.landcover(landcover.get((i * COARSE).min(landcover.w - 1), (j * COARSE).min(landcover.h - 1)));
            // Grade: cost rises steeply past 1.5 % (the baker's long profile smooths the rest).
            let mut v = 100.0 / (1.0 + (s / 0.015).powi(2));
            if lc.is_water {
                v = 1.0;
            } else if lc.name == "town" || lc.name == "village" {
                v *= 0.1;
            } else if lc.is_forest {
                v *= 0.7;
            }
            if river.get(i, j) {
                v *= 0.2;
            }
            speed.set(i, j, v.clamp(1.0, 120.0) as u8);
        }
    }
    // Opposite edges: west to east or south to north, by the seed.
    let t0 = 0.2 + 0.6 * noise::hash01(1, 2, seed);
    let t1 = 0.2 + 0.6 * noise::hash01(3, 4, seed);
    let inset = cell * 0.5;
    let (a, b): (Vec2, Vec2) = if noise::hash01(5, 6, seed) < 0.5 {
        ([inset, t0 * size], [size - inset, t1 * size])
    } else {
        ([t0 * size, inset], [t1 * size, size - inset])
    };
    let route = Pathfinder::new().find(&speed, cell, a, b)?;
    // Railway curves are wide: smooth twice (Chaikin) and keep the edge points.
    let pts = crate::roads::chaikin(&crate::roads::chaikin(&route));
    Some(Railway { id, points: pts, props: RailProps { tracks: p.tracks.clamp(1, 2) } })
}

/// Drop buildings within the formation and its side slopes.
pub fn clear_buildings(buildings: &mut Vec<Building>, rail: &Railway) {
    let clear = if rail.props.tracks >= 2 { 20.0 } else { 16.0 };
    buildings
        .retain(|b| !b.ring.iter().any(|&q| rail.points.windows(2).any(|s| raster::seg_dist(q, s[0], s[1]) < clear)));
}
