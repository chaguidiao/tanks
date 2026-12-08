//! Baker: a pure function `(authoring package, data) -> baked package` (TERRAIN.md §1, §2.3).
//!
//! Steps: edited elevation → rasterise forests → carve rivers → cut/fill roads → buildings
//! (identity, entrances) → quantise elevation → water depth → vegetation (canopy height,
//! density) → per-class speed rasters and contours tile by tile (`TILE` cells, worker threads,
//! reused from the previous bake where their inputs did not change) → hashes.
//!
//! Layers are stored as one zstd block each, not as tiles: a map loads whole (DESIGN.md §14,
//! tiled bake decision). A road crossing a river acts as an implicit bridge.

use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sim_data::TerrainData;

use crate::contour::{self, ContourKind, ContourLine, ContourSpec};
use crate::features::{BuildingClass, ForestKind, RoadClass};
use crate::hash::StableHasher;
use crate::lazy::LazyGrid;
use crate::mobility::{self, MobilityClass};
use crate::raster;
use crate::{AuthoringPackage, Features, Grid, Heightfield, MapManifest, Result, TerrainError, Vec2};

/// Bump when baker output changes for the same input.
pub const BAKER_VERSION: u32 = 8;

/// Elevation quantisation step (m) in the baked package.
pub const ELEVATION_STEP: f64 = 0.02;

#[derive(Debug, Clone, PartialEq)]
pub struct MobilityLayer {
    pub class: MobilityClass,
    /// Planning speed, units of `mobility::SPEED_QUANTUM` m/s. Decoded on first use.
    pub speed: LazyGrid,
}

/// A building in the baked map (TODO H8): identity, construction and entrances, for infantry
/// occupancy and foot routes. Floors, capacity and protection come from the class's entry in
/// `data/terrain/buildings.ron` (`TerrainData::floors` and friends).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BakedBuilding {
    /// 1-based; the value of its cells in `BakedMap::building_id`.
    pub id: u32,
    /// Id of the authoring footprint feature.
    pub feature_id: u32,
    pub class: BuildingClass,
    pub height_m: f32,
    pub centroid: [f32; 2],
    /// Footprint area (one floor).
    pub footprint_m2: f32,
    /// Raster cells it owns; 0 for a footprint smaller than a cell (it then blocks nothing and
    /// cannot be entered).
    pub cells: u32,
    /// Entrances: midpoints of walls with dry, open ground outside and one of the building's own
    /// cells just inside. A squad enters the building only through these (foot raster).
    pub entrances: Vec<[f32; 2]>,
}

/// A bridge (M8d, TERRAIN.md §5.2): the cells where a road crosses water on a deck, with its
/// military load class (authored, else the default).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BakedBridge {
    /// 1-based, in raster order of the first cell.
    pub id: u32,
    /// Cell indices (row-major) of the deck over water.
    pub cells: Vec<u32>,
    pub centre: [f32; 2],
    /// The two cells furthest apart along the deck (its ends).
    pub ends: [[f32; 2]; 2],
    pub mlc: f32,
    /// The class was authored (features/bridges.geojson), not the default.
    pub authored: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BakedMap {
    pub manifest: MapManifest,
    pub input_hash: u64,
    pub elevation: Heightfield,
    pub landcover: Grid<u8>,
    pub soil: Grid<u8>,
    /// Water depth (m), quantised to centimetres.
    pub water_depth: Grid<f32>,
    /// Building owning each cell (`BakedBuilding::id`); 0 = none. Where footprints overlap the
    /// tallest owns the cell, so the cell's building height is its owner's
    /// (`building_height_at`).
    pub building_id: Grid<u32>,
    pub buildings: Vec<BakedBuilding>,
    /// Bridges, in raster order (M8d).
    pub bridges: Vec<BakedBridge>,
    /// Canopy / obstruction height above ground per cell, `CANOPY_STEP` m units (TERRAIN.md
    /// §5.3): the land-cover class's height unless a forest stand or the authored
    /// `canopy_height` layer sets it.
    pub canopy: Grid<u8>,
    /// Vegetation density 0–255 scaling the class's attenuation (255 = class value).
    pub veg_density: Grid<u8>,
    pub mobility: Vec<MobilityLayer>,
    /// Fingerprint of the mobility data the rasters were computed with (incremental bake).
    pub mobility_key: u64,
    /// Contours, tile by tile (lines end at tile borders, where the next tile's lines continue).
    pub contours: Vec<ContourLine>,
    /// Index of each tile's first line in `contours` (tiles in raster order, plus an end entry).
    pub contour_tile_start: Vec<u32>,
    pub features: Features,
    /// Ice on water cells (cm): a scenario's season (`season::apply`), 0 as baked; not stored.
    pub ice_cm: f32,
}

impl BakedMap {
    /// Planning raster of a mobility class. A configured vehicle (`<base>~<config>`, plan
    /// QB-QUICK-BATTLE-WORKSHOP §11) plans on its base vehicle's raster: the bake does not know
    /// configurations, and a module changes the physics the sim computes, not the planning cap.
    pub fn mobility(&self, class_id: &str) -> Option<&MobilityLayer> {
        let find = |id: &str| self.mobility.iter().find(|m| m.class.id == id);
        find(class_id).or_else(|| class_id.split_once('~').and_then(|(base, _)| find(base)))
    }

    /// Building at a point, if any.
    pub fn building_at(&self, x: f64, y: f64) -> Option<&BakedBuilding> {
        let (i, j) = self.elevation.cell_of(x, y);
        self.building(self.building_id.get(i, j))
    }

    /// Terrain speed cap (m/s) of a class at a cell, with this map's ice (`season`).
    pub fn cap_at(&self, class: &MobilityClass, td: &TerrainData, i: usize, j: usize) -> f64 {
        crate::season::cap(class, td, self.landcover.get(i, j), self.water_depth.get(i, j), self.ice_cm)
    }

    /// Building height above ground at a cell (m, decimetre steps; 0 = no building).
    #[inline]
    pub fn building_height_at(&self, i: usize, j: usize) -> f32 {
        match self.building_id.get(i, j) {
            0 => 0.0,
            id => self.buildings.get(id as usize - 1).map_or(0.0, |b| b.height_m),
        }
    }

    pub fn building(&self, id: u32) -> Option<&BakedBuilding> {
        (id as usize).checked_sub(1).and_then(|k| self.buildings.get(k))
    }

    /// A building squads can enter at `at`, else the one whose centroid is nearest within
    /// `radius` m (a plan checkpoint placed beside a house).
    pub fn enterable_building_near(&self, at: Vec2, radius: f64) -> Option<&BakedBuilding> {
        if let Some(b) = self.building_at(at[0], at[1]).filter(|b| !b.entrances.is_empty()) {
            return Some(b);
        }
        let d = |b: &BakedBuilding| libm::hypot(b.centroid[0] as f64 - at[0], b.centroid[1] as f64 - at[1]);
        self.buildings.iter().filter(|b| !b.entrances.is_empty() && d(b) <= radius).min_by(|a, b| d(a).total_cmp(&d(b)))
    }

    /// Where a foot route into a building should end: the centre of the building's cell that is
    /// open on the foot raster (interior or entrance) nearest its centroid. `None` if the map has
    /// no foot raster or the building cannot be entered.
    pub fn building_goal(&self, id: u32) -> Option<Vec2> {
        let b = self.building(id)?;
        let foot = self.mobility(mobility::FOOT_CLASS)?;
        let cell = self.manifest.cell_size_m;
        let (ci, cj) = self.elevation.cell_of(b.centroid[0] as f64, b.centroid[1] as f64);
        let r = (libm::sqrt(b.footprint_m2 as f64) / cell) as i64 + 3;
        let mut best: Option<(i64, Vec2)> = None;
        for dj in -r..=r {
            for di in -r..=r {
                let (i, j) = (ci as i64 + di, cj as i64 + dj);
                if !self.building_id.in_bounds(i, j) {
                    continue;
                }
                let (i, j) = (i as usize, j as usize);
                if self.building_id.get(i, j) == id && foot.speed.get(i, j) > 0 {
                    let d = di * di + dj * dj;
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, [(i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell]));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Hash of all baked output (determinism check).
    pub fn output_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        h.u64(self.input_hash);
        for &v in &self.elevation.z.data {
            h.f32(v);
        }
        h.write(&self.landcover.data);
        h.write(&self.soil.data);
        for &v in &self.water_depth.data {
            h.f32(v);
        }
        h.write(&self.canopy.data);
        h.write(&self.veg_density.data);
        for &v in &self.building_id.data {
            h.u32(v);
        }
        for b in &self.bridges {
            h.u32(b.id);
            h.f32(b.mlc);
            h.u32(b.cells.len() as u32);
            for &k in &b.cells {
                h.u32(k);
            }
        }
        for b in &self.buildings {
            h.u32(b.id);
            h.u32(b.feature_id);
            h.u8(b.class as u8);
            h.f32(b.height_m);
            h.f32(b.centroid[0]);
            h.f32(b.centroid[1]);
            h.f32(b.footprint_m2);
            h.u32(b.cells);
            h.u32(b.entrances.len() as u32);
            for e in &b.entrances {
                h.f32(e[0]);
                h.f32(e[1]);
            }
        }
        h.u64(self.mobility_key);
        for m in &self.mobility {
            h.str(&m.class.id);
            h.u64(m.speed.hash());
        }
        for &t in &self.contour_tile_start {
            h.u32(t);
        }
        for c in &self.contours {
            h.f32(c.level);
            h.u8(c.kind as u8);
            h.u8(c.closed as u8);
            for p in &c.points {
                h.f32(p[0]);
                h.f32(p[1]);
            }
        }
        h.finish()
    }
}

/// Per-feature nearest-distance scratch over the full grid; reset via the touched list.
struct Nearest {
    d: Vec<f32>,
    s: Vec<f32>,
    touched: Vec<u32>,
}

impl Nearest {
    fn new(n: usize) -> Self {
        Self { d: vec![f32::INFINITY; n], s: vec![0.0; n], touched: Vec::new() }
    }

    fn visit(&mut self, w: usize, i: usize, j: usize, d: f64, s: f64) {
        let k = j * w + i;
        if self.d[k] == f32::INFINITY {
            self.touched.push(k as u32);
        }
        if (d as f32) < self.d[k] {
            self.d[k] = d as f32;
            self.s[k] = s as f32;
        }
    }

    fn drain(&mut self) -> Vec<(usize, f32, f32)> {
        let out = self.touched.iter().map(|&k| (k as usize, self.d[k as usize], self.s[k as usize])).collect();
        for &k in &self.touched {
            self.d[k as usize] = f32::INFINITY;
        }
        self.touched.clear();
        out
    }
}

/// Sample a polyline at `step` metres: (along-distance, point).
fn resample(pts: &[[f64; 2]], step: f64) -> Vec<(f64, [f64; 2])> {
    let mut out = Vec::new();
    let mut s0 = 0.0;
    for k in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[k], pts[k + 1]);
        let len = libm::sqrt((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2));
        let n = libm::ceil(len / step).max(1.0) as usize;
        for t in 0..n {
            let f = t as f64 / n as f64;
            out.push((s0 + f * len, [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])]));
        }
        s0 += len;
    }
    if let Some(&last) = pts.last() {
        out.push((s0, last));
    }
    out
}

/// Linear interpolation of a profile sampled at increasing `s`.
fn interp(profile: &[(f64, f64)], s: f64) -> f64 {
    match profile.binary_search_by(|p| p.0.total_cmp(&s)) {
        Ok(i) => profile[i].1,
        Err(0) => profile.first().map_or(0.0, |p| p.1),
        Err(i) if i >= profile.len() => profile.last().map_or(0.0, |p| p.1),
        Err(i) => {
            let (a, b) = (profile[i - 1], profile[i]);
            let t = if b.0 > a.0 { (s - a.0) / (b.0 - a.0) } else { 0.0 };
            a.1 + (b.1 - a.1) * t
        }
    }
}

fn smooth(v: &mut [f64], radius: usize) {
    if v.len() < 3 || radius == 0 {
        return;
    }
    let src = v.to_vec();
    for (i, out) in v.iter_mut().enumerate() {
        let lo = i.saturating_sub(radius);
        let hi = (i + radius + 1).min(src.len());
        *out = src[lo..hi].iter().sum::<f64>() / (hi - lo) as f64;
    }
}

pub fn bake(pkg: &AuthoringPackage, td: &TerrainData, classes: &[MobilityClass]) -> BakedMap {
    rebake(None, pkg, td, classes, &[], &mut BakeTimes::default())
}

/// Wall-clock time per bake stage (s), for `tanks-headless perf` (TODO H6).
#[derive(Debug, Clone, Copy, Default)]
pub struct BakeTimes {
    pub carve: f64,
    pub tiles: f64,
    pub total: f64,
    /// Tiles whose planning rasters / contours were recomputed, of `tiles_total`.
    pub mobility_tiles: usize,
    pub contour_tiles: usize,
    pub tiles_total: usize,
}

/// Bake, reusing the planning-raster and contour tiles of `prev` whose inputs did not change
/// (TERRAIN.md §2.1, §4.2 live preview). The result is identical to a full bake: carving runs
/// over the whole map (a river's water surface depends on its whole course), and a tile is
/// recomputed when any cell its outputs read (the tile plus a one-cell margin for slopes) or the
/// mobility data changed. `touched`: cell rectangles `[i0, j0, i1, j1)` where `prev` was changed
/// after its bake (the editor's live brush preview writes into the baked elevation); their tiles
/// are always recomputed.
pub fn rebake(
    prev: Option<&BakedMap>,
    pkg: &AuthoringPackage,
    td: &TerrainData,
    classes: &[MobilityClass],
    touched: &[[usize; 4]],
    times: &mut BakeTimes,
) -> BakedMap {
    let t0 = std::time::Instant::now();
    let m = &pkg.manifest;
    let c = carve(pkg, td);
    times.carve = t0.elapsed().as_secs_f64();
    let t1 = std::time::Instant::now();
    let interior = mobility::quantise(td.foot.building_interior_speed_mps.get());
    let per_kg = td.bridges.mlc_per_kg.get();
    let luts: Vec<ClassLut> = classes.iter().map(|k| ClassLut::new(k, td)).collect();
    // Heavy vehicles through wood buildings (TODO D4b): (min mass kg, speed) per class.
    let push: Vec<Option<(f64, u8)>> = sim_data::BuildingClass::ALL
        .iter()
        .map(|&cl| td.building(cl).push.as_ref().map(|p| (p.min_mass_kg.get(), mobility::quantise(p.speed_mps.get()))))
        .collect();
    let key = mobility_key(&luts, interior, per_kg, &push);
    let grid = TileGrid::new(m.width_cells, m.height_cells);
    let prev = prev.filter(|p| {
        p.elevation.z.w == m.width_cells
            && p.elevation.z.h == m.height_cells
            && p.manifest.cell_size_m == m.cell_size_m
            && p.mobility_key == key
            && p.mobility.len() == classes.len()
            && p.mobility.iter().zip(classes).all(|(l, k)| l.class == *k)
            && p.contour_tile_start.len() == grid.count() + 1
    });
    let (mut mob_dirty, mut con_dirty) = match prev {
        Some(p) => dirty_tiles(&grid, p, &c),
        None => (vec![true; grid.count()], vec![true; grid.count()]),
    };
    for &[i0, j0, i1, j1] in touched {
        let (i1, j1) = (i1.min(grid.w), j1.min(grid.h));
        if i0 < i1 && j0 < j1 {
            for ty in j0.saturating_sub(1) / TILE..=(j1).min(grid.h - 1) / TILE {
                for tx in i0.saturating_sub(1) / TILE..=(i1).min(grid.w - 1) / TILE {
                    mob_dirty[ty * grid.tw + tx] = true;
                    con_dirty[ty * grid.tw + tx] = true;
                }
            }
        }
    }
    times.tiles_total = grid.count();
    times.mobility_tiles = mob_dirty.iter().filter(|&&d| d).count();
    times.contour_tiles = con_dirty.iter().filter(|&&d| d).count();
    let tiles = bake_tiles(&grid, &c, &luts, interior, &push, per_kg, prev, &mob_dirty, &con_dirty);
    times.tiles = t1.elapsed().as_secs_f64();
    let mobility = classes
        .iter()
        .zip(tiles.speed)
        .map(|(k, g)| MobilityLayer { class: k.clone(), speed: LazyGrid::new(g) })
        .collect();
    let mut contour_tile_start = Vec::with_capacity(grid.count() + 1);
    let mut contours = Vec::new();
    for lines in tiles.contours {
        contour_tile_start.push(contours.len() as u32);
        contours.extend(lines);
    }
    contour_tile_start.push(contours.len() as u32);
    let out = BakedMap {
        manifest: m.clone(),
        input_hash: pkg.input_hash(),
        elevation: c.hf,
        landcover: c.landcover,
        soil: c.soil,
        water_depth: c.water,
        building_id: c.building_id,
        buildings: c.buildings,
        bridges: c.bridges,
        canopy: c.canopy,
        veg_density: c.veg,
        mobility,
        mobility_key: key,
        contours,
        contour_tile_start,
        features: pkg.features.clone(),
        ice_cm: 0.0,
    };
    times.total = t0.elapsed().as_secs_f64();
    out
}

/// Everything the tiles read: the carved layers of the whole map.
struct Carved {
    hf: Heightfield,
    landcover: Grid<u8>,
    soil: Grid<u8>,
    water: Grid<f32>,
    building_id: Grid<u32>,
    /// Building cells open to foot movement (interior and entrance cells).
    foot_open: Vec<bool>,
    buildings: Vec<BakedBuilding>,
    bridges: Vec<BakedBridge>,
    canopy: Grid<u8>,
    veg: Grid<u8>,
}

/// Canopy heights are stored in steps of this many metres (u8: up to 63.75 m). Every class
/// height in `landcover.ron` is a multiple, so the raster reproduces the class values exactly.
pub const CANOPY_STEP: f64 = 0.25;

pub fn canopy_steps(m: f64) -> u8 {
    libm::round(m / CANOPY_STEP).clamp(0.0, 255.0) as u8
}

fn carve(pkg: &AuthoringPackage, td: &TerrainData) -> Carved {
    let m = &pkg.manifest;
    let cell = m.cell_size_m;
    let (w, h) = (m.width_cells, m.height_cells);
    let mut hf = pkg.edited_elevation();
    let mut landcover = pkg.landcover.clone();
    let mut soil = pkg.soil.clone();
    let mut water = Grid::new(w, h, 0.0f32);
    let mut near = Nearest::new(w * h);
    let lc = |name: &str| td.landcover_id(name).unwrap_or(0);
    let soil_id = |name: &str| td.soils.iter().find(|s| s.name == name).map_or(0, |s| s.id);

    // Forests first so rivers and roads cut through them. A stand's canopy height overrides the
    // class height where the cell is still forest after carving.
    let mut stand_height: Option<Grid<u8>> = None;
    for f in &pkg.features.forests {
        let id = match f.props.kind {
            ForestKind::Deciduous => lc("deciduous_forest"),
            ForestKind::Coniferous => lc("coniferous_forest"),
        };
        let q = canopy_steps(f.props.height_m as f64).max(1);
        let sh = stand_height.get_or_insert_with(|| Grid::new(w, h, 0));
        raster::fill_polygon(&f.ring, cell, w, h, |i, j| {
            landcover.set(i, j, id);
            sh.set(i, j, q);
        });
    }
    // Rivers: trapezoidal channel below a water surface that never rises downstream.
    let water_lc = lc("water");
    for r in &pkg.features.rivers {
        if r.points.len() < 2 {
            continue;
        }
        let samples = resample(&r.points, cell);
        let mut surf: Vec<f64> = samples.iter().map(|(_, p)| hf.height(p[0], p[1])).collect();
        smooth(&mut surf, 3);
        for k in 1..surf.len() {
            surf[k] = surf[k].min(surf[k - 1]);
        }
        let surface: Vec<(f64, f64)> = samples.iter().zip(&surf).map(|((s, _), &z)| (*s, z)).collect();
        let mut vs = 0.0;
        let mut widths = Vec::new();
        let mut depths = Vec::new();
        for k in 0..r.points.len() {
            if k > 0 {
                let (a, b) = (r.points[k - 1], r.points[k]);
                vs += libm::sqrt((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2));
            }
            widths.push((vs, *r.props.width_m.get(k).unwrap_or(&4.0) as f64));
            depths.push((vs, *r.props.depth_m.get(k).unwrap_or(&1.0) as f64));
        }
        let max_w = widths.iter().map(|p| p.1).fold(0.0, f64::max);
        let max_d = depths.iter().map(|p| p.1).fold(0.0, f64::max);
        let reach = max_w / 2.0 + (max_d * 3.0).max(cell * 2.0);
        raster::near_polyline(&r.points, reach, cell, w, h, |i, j, d, s| near.visit(w, i, j, d, s));
        for (k, d, s) in near.drain() {
            let (d, s) = (d as f64, s as f64);
            let half = interp(&widths, s) / 2.0;
            let depth = interp(&depths, s);
            let z_s = interp(&surface, s);
            let bank = (depth * 3.0).max(cell * 2.0);
            let z_old = hf.z.data[k] as f64;
            let z_new = if d <= half {
                // Flat bed in the inner 60 %, linear rise to the waterline at the edge.
                let t = ((d / half - 0.6) / 0.4).clamp(0.0, 1.0);
                z_s - depth * (1.0 - t)
            } else {
                // Bank: from the waterline back up to the original surface.
                let t = ((d - half) / bank).clamp(0.0, 1.0);
                z_s + (z_old - z_s) * t
            };
            if z_new < z_old {
                hf.z.data[k] = z_new as f32;
            }
            if d <= half {
                let wd = (z_s - hf.z.data[k] as f64).max(0.0) as f32;
                if wd > water.data[k] {
                    water.data[k] = wd;
                }
                if wd > 0.05 {
                    landcover.data[k] = water_lc;
                }
            }
        }
    }

    // Lakes (H2): ground below the level inside the shore ring is flooded.
    for l in &pkg.features.lakes {
        let level = l.props.level_m as f64;
        raster::fill_polygon(&l.ring, cell, w, h, |i, j| {
            let k = j * w + i;
            let d = (level - hf.z.data[k] as f64).max(0.0) as f32;
            if d > water.data[k] {
                water.data[k] = d;
            }
            if d > 0.05 {
                landcover.data[k] = water_lc;
            }
        });
    }

    // Railways (H2): grade the formation to a gentle profile (long moving average, so the line
    // runs on embankments across valleys and in cuttings through crests), with side slopes back
    // to the ground. Over water the line is on a bridge vehicles cannot use: the water stays.
    let rail_lc = lc("rail");
    for r in &pkg.features.railways {
        if r.points.len() < 2 {
            continue;
        }
        let samples = resample(&r.points, cell);
        let mut prof: Vec<f64> = samples.iter().map(|(_, p)| hf.height(p[0], p[1])).collect();
        // ~400 m moving average, three passes: grades near 1-2 % on rolling ground.
        let rad = (200.0 / cell).max(1.0) as usize;
        for _ in 0..3 {
            smooth(&mut prof, rad);
        }
        let profile: Vec<(f64, f64)> = samples.iter().zip(&prof).map(|((s, _), &z)| (*s, z)).collect();
        let half = if r.props.tracks >= 2 { 6.0 } else { 3.5 };
        // Side slopes 1:1.5 up to 9 m of fill or cut.
        let side = 9.0 * 1.5;
        raster::near_polyline(&r.points, half + side, cell, w, h, |i, j, d, s| near.visit(w, i, j, d, s));
        for (k, d, s) in near.drain() {
            if water.data[k] > 0.0 {
                continue;
            }
            let (d, s) = (d as f64, s as f64);
            let target = interp(&profile, s);
            let z = hf.z.data[k] as f64;
            let z_new = if d <= half {
                target
            } else {
                // Embankment or cutting face: within 1:1.5 of the formation edge.
                let reach = (d - half) / 1.5;
                z.clamp(target - reach, target + reach)
            };
            hf.z.data[k] = z_new as f32;
            if d <= half.max(cell * 0.75) {
                landcover.data[k] = rail_lc;
            }
        }
    }

    // Fords (D7): the water is at most the ford's depth within the river's half-width of it; the
    // bed is raised to match.
    let mut ford_cells: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for f in &pkg.features.fords {
        let half = pkg
            .features
            .rivers
            .iter()
            .filter_map(|r| {
                r.points.windows(2).zip(r.props.width_m.windows(2)).find_map(|(s, wd)| {
                    (raster::seg_dist(f.at, s[0], s[1]) <= wd[0].max(wd[1]) as f64)
                        .then_some(wd[0].max(wd[1]) as f64 / 2.0)
                })
            })
            .fold(cell, f64::max)
            + cell;
        raster::near_polyline(&[f.at, f.at], half, cell, w, h, |i, j, _, _| {
            let k = j * w + i;
            let d = water.data[k];
            if d > 0.0 {
                ford_cells.insert(k as u32);
                if d > f.props.depth_m {
                    hf.z.data[k] += d - f.props.depth_m;
                    water.data[k] = f.props.depth_m;
                }
            }
        });
    }

    // Roads: flatten the corridor to a smoothed longitudinal profile (cut and fill).
    let water_before = water.clone();
    // Load class of the deck cells, from the class of the road that bridged them (D9).
    let mut deck_mlc: std::collections::BTreeMap<u32, f32> = std::collections::BTreeMap::new();
    for r in &pkg.features.roads {
        if r.points.len() < 2 {
            continue;
        }
        let samples = resample(&r.points, cell);
        let mut prof: Vec<f64> = samples.iter().map(|(_, p)| hf.height(p[0], p[1])).collect();
        // ~60 m moving average, twice: gentle grades, embankments over dips, cuttings through crests.
        let rad = (30.0 / cell).max(1.0) as usize;
        smooth(&mut prof, rad);
        smooth(&mut prof, rad);
        let profile: Vec<(f64, f64)> = samples.iter().zip(&prof).map(|((s, _), &z)| (*s, z)).collect();
        let half = r.props.width_m as f64 / 2.0;
        let shoulder = (cell * 2.0).max(6.0);
        let road_mlc = td.bridges.mlc_for(road_class_name(r.props.class)) as f32;
        let (road_lc, road_soil) = match r.props.class {
            RoadClass::Main => (lc("road"), Some(soil_id("paved"))),
            RoadClass::Secondary => (lc("road"), Some(soil_id("gravel"))),
            RoadClass::Track => (lc("track"), None),
            RoadClass::Street => (lc("road"), Some(soil_id("paved"))),
        };
        raster::near_polyline(&r.points, half + shoulder, cell, w, h, |i, j, d, s| near.visit(w, i, j, d, s));
        for (k, d, s) in near.drain() {
            let (d, s) = (d as f64, s as f64);
            let target = interp(&profile, s);
            let blend = if d <= half { 1.0 } else { 1.0 - (d - half) / shoulder };
            let z = hf.z.data[k] as f64;
            hf.z.data[k] = (z + (target - z) * blend.clamp(0.0, 1.0)) as f32;
            // Cell centres within half a cell of the road line carry the road, so narrow roads
            // still form a continuous raster corridor.
            if d <= half.max(cell * 0.75) {
                landcover.data[k] = road_lc;
                if let Some(sid) = road_soil {
                    soil.data[k] = sid;
                }
            }
            // Implicit bridge / culvert: the deck spans at least 1.5 cells either side of the
            // centreline so the crossing is never narrower than a vehicle's tracking error.
            // A track through a ford stays in the water (no deck).
            let fords_here = r.props.class == RoadClass::Track && ford_cells.contains(&(k as u32));
            if d <= half.max(cell * 1.5) && !fords_here {
                if water.data[k] > 0.0 {
                    let e = deck_mlc.entry(k as u32).or_insert(0.0f32);
                    *e = e.max(road_mlc);
                }
                water.data[k] = 0.0;
            }
        }
    }

    // Buildings: footprint cells carry the building height (LOS obstruction, no-go for vehicles)
    // and the id of the building owning them (the tallest where footprints overlap).
    let mut buildings = Grid::new(w, h, 0.0f32); // tallest footprint height per cell (scratch)
    let mut building_id = Grid::new(w, h, 0u32);
    for (n, b) in pkg.features.buildings.iter().enumerate() {
        let hgt = (libm::round(b.props.height_m as f64 * 10.0) / 10.0) as f32;
        raster::fill_polygon(&b.ring, cell, w, h, |i, j| {
            let k = j * w + i;
            if building_id.data[k] == 0 || hgt > buildings.data[k] {
                building_id.data[k] = n as u32 + 1;
            }
            buildings.data[k] = buildings.data[k].max(hgt);
        });
    }

    // Quantise so in-memory bakes equal loaded bakes bit-for-bit.
    for v in hf.z.data.iter_mut() {
        *v = (libm::round(*v as f64 / ELEVATION_STEP) * ELEVATION_STEP) as f32;
    }
    for v in water.data.iter_mut() {
        *v = (libm::round(*v as f64 * 100.0) / 100.0) as f32;
    }
    let (buildings_list, foot_open) = identify_buildings(pkg, &building_id, &water, td.foot.fording_depth_m.get());
    drop(buildings);
    let bridges =
        find_bridges(&water_before, &water, &pkg.features.bridges, cell, &deck_mlc, td.bridges.default_mlc.get());

    // Vegetation (H4): class canopy and full density, then stands and the authored overrides.
    let class_canopy: Vec<u8> = (0..=255u8).map(|id| canopy_steps(td.landcover(id).canopy_height_m.get())).collect();
    let mut canopy = landcover.map(|id| class_canopy[id as usize]);
    if let Some(sh) = &stand_height {
        for (k, &q) in sh.data.iter().enumerate() {
            if q > 0 && td.landcover(landcover.data[k]).is_forest {
                canopy.data[k] = q;
            }
        }
    }
    if let Some(g) = &pkg.canopy_height {
        for (c, &q) in canopy.data.iter_mut().zip(&g.data) {
            if q > 0 {
                *c = q;
            }
        }
    }
    let veg = pkg.veg_density.clone().unwrap_or_else(|| Grid::new(w, h, 255));
    Carved { hf, landcover, soil, water, building_id, foot_open, buildings: buildings_list, bridges, canopy, veg }
}

/// Planning-speed lookup of one class: terrain cap per land-cover id (dry), fording depth.
struct ClassLut {
    cap: [f64; 256],
    class: MobilityClass,
}

impl ClassLut {
    fn new(class: &MobilityClass, td: &TerrainData) -> Self {
        let mut cap = [0.0; 256];
        for (id, c) in cap.iter_mut().enumerate() {
            *c = mobility::terrain_cap(class, td, id as u8, 0.0);
        }
        Self { cap, class: class.clone() }
    }

    /// `mobility::speed_raster` for one cell.
    #[inline]
    fn speed(&self, landcover: u8, water: f32, slope: f64) -> u8 {
        let cap = if water as f64 > self.class.fording_depth { 0.0 } else { self.cap[landcover as usize] };
        mobility::quantise(cap * mobility::slope_factor(&self.class, slope))
    }
}

fn mobility_key(luts: &[ClassLut], interior: u8, per_kg: f64, push: &[Option<(f64, u8)>]) -> u64 {
    let mut h = StableHasher::new();
    h.u8(interior);
    h.f64(per_kg);
    for p in push {
        if let Some((m, s)) = p {
            h.f64(*m);
            h.u8(*s);
        } else {
            h.u8(255);
        }
    }
    for l in luts {
        l.cap.iter().for_each(|&v| h.f64(v));
    }
    h.finish()
}

/// Square processing tiles of `TILE` cells (TERRAIN.md §2.1).
pub const TILE: usize = 256;

struct TileGrid {
    w: usize,
    h: usize,
    tw: usize,
    th: usize,
}

impl TileGrid {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, tw: w.div_ceil(TILE), th: h.div_ceil(TILE) }
    }
    fn count(&self) -> usize {
        self.tw * self.th
    }
    /// Cell range [i0, i1) × [j0, j1) of tile t.
    fn rect(&self, t: usize) -> [usize; 4] {
        let (tx, ty) = (t % self.tw, t / self.tw);
        [tx * TILE, ty * TILE, ((tx + 1) * TILE).min(self.w), ((ty + 1) * TILE).min(self.h)]
    }
    fn of_cell(&self, i: usize, j: usize) -> usize {
        (j / TILE) * self.tw + i / TILE
    }
    /// Mark every tile whose cells lie within `margin` cells of (i, j).
    fn mark(&self, dirty: &mut [bool], i: usize, j: usize, margin: usize) {
        let (ia, ib) = (i.saturating_sub(margin), (i + margin).min(self.w - 1));
        let (ja, jb) = (j.saturating_sub(margin), (j + margin).min(self.h - 1));
        for ty in ja / TILE..=jb / TILE {
            for tx in ia / TILE..=ib / TILE {
                dirty[ty * self.tw + tx] = true;
            }
        }
    }
}

/// Tiles to recompute: (planning rasters, contours). A planning cell reads its own land cover,
/// water, building and bridge state and the elevation of its four neighbours (slope); contours
/// read the nodes of their cells. Every changed cell marks the tiles within one cell of it.
fn dirty_tiles(g: &TileGrid, prev: &BakedMap, c: &Carved) -> (Vec<bool>, Vec<bool>) {
    let mut mob = vec![false; g.count()];
    let mut con = vec![false; g.count()];
    let w = g.w;
    for k in 0..w * g.h {
        let (i, j) = (k % w, k / w);
        if prev.elevation.z.data[k] != c.hf.z.data[k] {
            g.mark(&mut mob, i, j, 1);
            g.mark(&mut con, i, j, 1);
        } else if prev.landcover.data[k] != c.landcover.data[k]
            || prev.water_depth.data[k] != c.water.data[k]
            || prev.building_id.data[k] != c.building_id.data[k]
        {
            g.mark(&mut mob, i, j, 1);
        }
    }
    // Entrances open building cells to foot movement; a moved entrance marks its tiles.
    let n = prev.buildings.len().max(c.buildings.len());
    for b in 0..n {
        let (old, new) = (prev.buildings.get(b), c.buildings.get(b));
        if old.map(|x| &x.entrances) != new.map(|x| &x.entrances) {
            for e in old.iter().chain(new.iter()).flat_map(|x| &x.entrances) {
                let (i, j) = c.hf.cell_of(e[0] as f64, e[1] as f64);
                g.mark(&mut mob, i, j, 2);
            }
        }
    }
    if prev.bridges != c.bridges {
        for b in prev.bridges.iter().chain(&c.bridges) {
            for &k in &b.cells {
                g.mark(&mut mob, k as usize % w, k as usize / w, 0);
            }
        }
    }
    (mob, con)
}

struct TileOut {
    speed: Vec<Grid<u8>>,
    contours: Vec<Vec<ContourLine>>,
}

/// Planning rasters and contours, tile by tile on worker threads. Each worker owns whole rows
/// of tiles, so it writes a contiguous band of every raster; results do not depend on
/// scheduling.
#[allow(clippy::too_many_arguments)]
fn bake_tiles(
    g: &TileGrid,
    c: &Carved,
    luts: &[ClassLut],
    interior: u8,
    push: &[Option<(f64, u8)>],
    per_kg: f64,
    prev: Option<&BakedMap>,
    mob_dirty: &[bool],
    con_dirty: &[bool],
) -> TileOut {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (w, h) = (g.w, g.h);
    let mut speed: Vec<Grid<u8>> = luts.iter().map(|_| Grid::new(w, h, 0u8)).collect();
    // Bridge cells per tile with their class.
    let mut closures: Vec<Vec<(u32, f32)>> = vec![Vec::new(); g.count()];
    for b in &c.bridges {
        for &k in &b.cells {
            closures[g.of_cell(k as usize % w, k as usize / w)].push((k, b.mlc));
        }
    }
    let spec = ContourSpec::default();
    let contours: Vec<Mutex<Vec<ContourLine>>> = (0..g.count()).map(|_| Mutex::new(Vec::new())).collect();
    // One work item per row of tiles: the matching band of every class raster.
    let mut bands: Vec<Vec<&mut [u8]>> = (0..g.th).map(|_| Vec::with_capacity(luts.len())).collect();
    for s in speed.iter_mut() {
        for (b, chunk) in s.data.chunks_mut(TILE * w).enumerate() {
            bands[b].push(chunk);
        }
    }
    let bands: Vec<Mutex<Option<Vec<&mut [u8]>>>> = bands.into_iter().map(|b| Mutex::new(Some(b))).collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16).min(g.th.max(1));
    let prev_speed: Option<Vec<&Grid<u8>>> = prev.map(|p| p.mobility.iter().map(|l| &*l.speed).collect());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut slope = Vec::new();
                loop {
                    let ty = next.fetch_add(1, Ordering::Relaxed);
                    if ty >= g.th {
                        break;
                    }
                    let mut band = bands[ty].lock().expect("band").take().expect("each band once");
                    let j_band = ty * TILE;
                    for tx in 0..g.tw {
                        let t = ty * g.tw + tx;
                        let [i0, j0, i1, j1] = g.rect(t);
                        if con_dirty[t] {
                            let lines = contour::extract_window(&c.hf, &spec, [i0, j0, i1, j1]);
                            *contours[t].lock().expect("tile") = lines;
                        } else if let Some(p) = prev {
                            let (a, b) = (p.contour_tile_start[t] as usize, p.contour_tile_start[t + 1] as usize);
                            *contours[t].lock().expect("tile") = p.contours[a..b].to_vec();
                        }
                        if !mob_dirty[t] {
                            let ps = prev_speed.as_ref().expect("clean tiles need a previous bake");
                            for (out, src) in band.iter_mut().zip(ps) {
                                for j in j0..j1 {
                                    let row = (j - j_band) * w;
                                    out[row + i0..row + i1].copy_from_slice(&src.data[j * w + i0..j * w + i1]);
                                }
                            }
                            continue;
                        }
                        slope.clear();
                        for j in j0..j1 {
                            for i in i0..i1 {
                                slope.push(c.hf.node_slope(i, j));
                            }
                        }
                        let tw = i1 - i0;
                        for (out, lut) in band.iter_mut().zip(luts) {
                            let mass_class = lut.class.mass_kg * per_kg;
                            for j in j0..j1 {
                                let row = (j - j_band) * w;
                                for i in i0..i1 {
                                    let k = j * w + i;
                                    out[row + i] = if c.building_id.data[k] != 0 {
                                        // Vehicles: no-go (TERRAIN.md §5.4), but a heavy one
                                        // pushes through a light building (TODO D4b). Foot: walls
                                        // are no-go, so a squad gets in only through an entrance
                                        // cell and then moves at the interior speed.
                                        let class = c.buildings[c.building_id.data[k] as usize - 1].class;
                                        let through = push[class_index(class)]
                                            .filter(|&(m, _)| !lut.class.foot && lut.class.mass_kg >= m);
                                        match through {
                                            Some((_, s)) => s,
                                            None if lut.class.foot && c.foot_open[k] => interior,
                                            None => 0,
                                        }
                                    } else {
                                        lut.speed(c.landcover.data[k], c.water.data[k], slope[(j - j0) * tw + i - i0])
                                    };
                                }
                            }
                            // A bridge below the vehicle's class is closed to it (TERRAIN.md §5.2).
                            for &(k, mlc) in &closures[t] {
                                let k = k as usize;
                                if (mlc as f64) < mass_class && c.building_id.data[k] == 0 {
                                    out[(k / w - j_band) * w + k % w] = 0;
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    TileOut { speed, contours: contours.into_iter().map(|m| m.into_inner().expect("tile")).collect() }
}

/// Bridges: cells that held water before the roads were cut and are dry decks after, grouped
/// into 4-connected pieces. An authored bridge line within 1.5 cells of a piece sets its class.
fn find_bridges(
    before: &Grid<f32>,
    after: &Grid<f32>,
    authored: &[crate::features::Bridge],
    cell: f64,
    deck_mlc: &std::collections::BTreeMap<u32, f32>,
    default_mlc: f64,
) -> Vec<BakedBridge> {
    let (w, h) = (before.w, before.h);
    let deck: Vec<bool> = before.data.iter().zip(&after.data).map(|(&b, &a)| b > 0.0 && a <= 0.0).collect();
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    for start in 0..w * h {
        if !deck[start] || seen[start] {
            continue;
        }
        let mut cells = Vec::new();
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(k) = stack.pop() {
            cells.push(k as u32);
            let (i, j) = (k % w, k / w);
            let mut push = |n: usize| {
                if deck[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            };
            if i > 0 {
                push(k - 1);
            }
            if i + 1 < w {
                push(k + 1);
            }
            if j > 0 {
                push(k - w);
            }
            if j + 1 < h {
                push(k + w);
            }
        }
        cells.sort_unstable();
        let at = |k: u32| [((k as usize % w) as f64 + 0.5) * cell, ((k as usize / w) as f64 + 0.5) * cell];
        let n = cells.len() as f64;
        let centre = cells.iter().map(|&k| at(k)).fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
        let far = |from: [f64; 2]| {
            cells
                .iter()
                .map(|&k| at(k))
                .max_by(|a, b| {
                    let d = |p: &[f64; 2]| (p[0] - from[0]).powi(2) + (p[1] - from[1]).powi(2);
                    d(a).total_cmp(&d(b))
                })
                .expect("one cell")
        };
        let e0 = far(centre);
        let e1 = far(e0);
        let near = |b: &crate::features::Bridge| {
            cells.iter().any(|&k| {
                let p = at(k);
                b.points.windows(2).any(|s| raster::seg_dist(p, s[0], s[1]) <= cell * 1.5)
            })
        };
        let own = authored.iter().find(|b| near(b));
        let road_mlc = cells.iter().filter_map(|k| deck_mlc.get(k).copied()).reduce(f32::max);
        out.push(BakedBridge {
            id: out.len() as u32 + 1,
            cells,
            centre: [centre[0] as f32, centre[1] as f32],
            ends: [[e0[0] as f32, e0[1] as f32], [e1[0] as f32, e1[1] as f32]],
            // Unauthored: the heaviest road class over the piece sets its class.
            mlc: own.map_or(road_mlc.unwrap_or(default_mlc as f32), |b| b.props.mlc),
            authored: own.is_some(),
        });
    }
    out
}

/// Building list with entrances, and the building cells open to foot movement: interior cells
/// (all four neighbours in the same building) and the inner cell of each entrance.
fn identify_buildings(
    pkg: &AuthoringPackage,
    ids: &Grid<u32>,
    water: &Grid<f32>,
    fording_m: f64,
) -> (Vec<BakedBuilding>, Vec<bool>) {
    let cell = pkg.manifest.cell_size_m;
    let (w, h) = (ids.w, ids.h);
    let mut cells = vec![0u32; pkg.features.buildings.len() + 1];
    let mut open = vec![false; w * h];
    for j in 0..h {
        for i in 0..w {
            let id = ids.get(i, j);
            if id == 0 {
                continue;
            }
            cells[id as usize] += 1;
            let same = |di: i64, dj: i64| {
                ids.in_bounds(i as i64 + di, j as i64 + dj) && ids.get_clamped(i as i64 + di, j as i64 + dj) == id
            };
            open[j * w + i] = same(1, 0) && same(-1, 0) && same(0, 1) && same(0, -1);
        }
    }
    let cell_at = |p: Vec2| -> Option<(usize, usize)> {
        let (i, j) = (libm::floor(p[0] / cell) as i64, libm::floor(p[1] / cell) as i64);
        ids.in_bounds(i, j).then_some((i as usize, j as usize))
    };
    let list = pkg
        .features
        .buildings
        .iter()
        .enumerate()
        .map(|(n, b)| {
            let id = n as u32 + 1;
            let ring = &b.ring;
            // Shoelace area and centroid; twice the signed area gives the winding (CCW > 0).
            let (mut a2, mut cx, mut cy) = (0.0, 0.0, 0.0);
            for k in 0..ring.len() {
                let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
                let cr = p[0] * q[1] - q[0] * p[1];
                a2 += cr;
                cx += (p[0] + q[0]) * cr;
                cy += (p[1] + q[1]) * cr;
            }
            let centroid = if libm::fabs(a2) > 1e-9 {
                [cx / (3.0 * a2), cy / (3.0 * a2)]
            } else {
                let k = ring.len().max(1) as f64;
                [ring.iter().map(|p| p[0]).sum::<f64>() / k, ring.iter().map(|p| p[1]).sum::<f64>() / k]
            };
            let mut entrances = Vec::new();
            for k in 0..ring.len() {
                let (a, q) = (ring[k], ring[(k + 1) % ring.len()]);
                let (dx, dy) = (q[0] - a[0], q[1] - a[1]);
                let len = libm::sqrt(dx * dx + dy * dy);
                if len < MIN_ENTRANCE_WALL_M {
                    continue;
                }
                let wind = if a2 >= 0.0 { 1.0 } else { -1.0 };
                let nrm = [wind * dy / len, -wind * dx / len];
                let mid = [(a[0] + q[0]) / 2.0, (a[1] + q[1]) / 2.0];
                // The building's own cell just inside the wall, with dry open ground on its
                // outward side (a four-neighbour, so A* can step in without cutting a corner).
                let inner = [0.5, 1.0].iter().find_map(|&f| {
                    let (i, j) = cell_at([mid[0] - nrm[0] * f * cell, mid[1] - nrm[1] * f * cell])?;
                    (ids.get(i, j) == id).then_some((i, j))
                });
                let Some((i, j)) = inner else { continue };
                let outside = [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)].into_iter().any(|(di, dj)| {
                    let (oi, oj) = (i as i64 + di, j as i64 + dj);
                    di as f64 * nrm[0] + dj as f64 * nrm[1] > 0.3
                        && ids.in_bounds(oi, oj)
                        && ids.get(oi as usize, oj as usize) == 0
                        && (water.get(oi as usize, oj as usize) as f64) <= fording_m
                });
                if outside {
                    open[j * w + i] = true;
                    entrances.push([mid[0] as f32, mid[1] as f32]);
                }
            }
            BakedBuilding {
                id,
                feature_id: b.id,
                class: b.props.class,
                height_m: (libm::round(b.props.height_m as f64 * 10.0) / 10.0) as f32,
                centroid: [centroid[0] as f32, centroid[1] as f32],
                footprint_m2: (libm::fabs(a2) / 2.0) as f32,
                cells: cells[id as usize],
                entrances,
            }
        })
        .collect();
    (list, open)
}

/// Name of a road class in `bridges.ron` (`mlc_by_road_class`).
pub fn road_class_name(c: RoadClass) -> &'static str {
    match c {
        RoadClass::Main => "main",
        RoadClass::Secondary => "secondary",
        RoadClass::Track => "track",
        RoadClass::Street => "street",
    }
}

/// Shortest wall that gets an entrance: a door and room to reach it.
const MIN_ENTRANCE_WALL_M: f64 = 2.0;

// --- baked package I/O --------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BakedManifest {
    pub map: MapManifest,
    pub baker_version: u32,
    pub input_hash: u64,
    pub output_hash: u64,
    /// Elevation = (offset_steps + stored u16) × ELEVATION_STEP.
    pub elevation_offset_steps: i64,
    pub mobility_classes: Vec<BakedClass>,
    #[serde(default)]
    pub mobility_key: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BakedClass {
    pub id: String,
    pub road_speed: f64,
    pub cross_country_speed: f64,
    pub max_slope: f64,
    pub fording_depth: f64,
    #[serde(default)]
    pub foot: bool,
    #[serde(default)]
    pub mass_kg: f64,
    /// Hash of the decoded planning raster (checked at load).
    #[serde(default)]
    pub speed_hash: u64,
}

const MAGIC: &[u8; 4] = b"TKL1";

fn write_layer(path: &Path, w: usize, h: usize, bytes: &[u8]) -> Result<()> {
    let z = zstd::encode_all(bytes, 9).map_err(|e| TerrainError::io(path, e))?;
    write_packed(path, w, h, &z)
}

fn write_packed(path: &Path, w: usize, h: usize, z: &[u8]) -> Result<()> {
    let mut f = std::fs::File::create(path).map_err(|e| TerrainError::io(path, e))?;
    let mut head = Vec::with_capacity(12);
    head.extend_from_slice(MAGIC);
    head.extend_from_slice(&(w as u32).to_le_bytes());
    head.extend_from_slice(&(h as u32).to_le_bytes());
    f.write_all(&head).map_err(|e| TerrainError::io(path, e))?;
    f.write_all(z).map_err(|e| TerrainError::io(path, e))
}

/// (w, h, compressed bytes) of a layer file.
fn read_packed(path: &Path) -> Result<(usize, usize, Vec<u8>)> {
    let mut f = std::fs::File::open(path).map_err(|e| TerrainError::io(path, e))?;
    let mut head = [0u8; 12];
    f.read_exact(&mut head).map_err(|e| TerrainError::io(path, e))?;
    if &head[0..4] != MAGIC {
        return Err(TerrainError::io(path, "bad layer magic"));
    }
    let w = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    let mut z = Vec::new();
    f.read_to_end(&mut z).map_err(|e| TerrainError::io(path, e))?;
    Ok((w, h, z))
}

fn read_layer(path: &Path) -> Result<(usize, usize, Vec<u8>)> {
    let (w, h, z) = read_packed(path)?;
    let bytes = zstd::decode_all(&z[..]).map_err(|e| TerrainError::io(path, e))?;
    Ok((w, h, bytes))
}

fn u8_grid(path: &Path) -> Result<Grid<u8>> {
    let (w, h, b) = read_layer(path)?;
    if b.len() != w * h {
        return Err(TerrainError::io(path, "layer size mismatch"));
    }
    Ok(Grid::from_vec(w, h, b))
}

fn u16_grid(path: &Path) -> Result<Grid<u16>> {
    let (w, h, b) = read_layer(path)?;
    if b.len() != w * h * 2 {
        return Err(TerrainError::io(path, "layer size mismatch"));
    }
    Ok(Grid::from_vec(w, h, b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()))
}

fn u32_grid(path: &Path) -> Result<Grid<u32>> {
    let (w, h, b) = read_layer(path)?;
    if b.len() != w * h * 4 {
        return Err(TerrainError::io(path, "layer size mismatch"));
    }
    Ok(Grid::from_vec(w, h, b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()))
}

fn u16_bytes(g: &Grid<u16>) -> Vec<u8> {
    g.data.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A planning raster read from disk and checked against its hash, kept compressed. The check
/// streams through a small buffer, so verifying a layer allocates no raster.
fn lazy_layer(path: &Path, hash: u64) -> Result<LazyGrid> {
    let (w, h, z) = read_packed(path)?;
    let mut dec = zstd::stream::read::Decoder::new(&z[..]).map_err(|e| TerrainError::io(path, e))?;
    let mut buf = vec![0u8; 1 << 16];
    let mut hasher = StableHasher::new();
    let mut n = 0usize;
    loop {
        let got = dec.read(&mut buf).map_err(|e| TerrainError::io(path, e))?;
        if got == 0 {
            break;
        }
        hasher.write(&buf[..got]);
        n += got;
    }
    if n != w * h {
        return Err(TerrainError::io(path, "layer size mismatch"));
    }
    if hasher.finish() != hash {
        return Err(TerrainError::io(path, "planning raster hash mismatch; re-bake"));
    }
    Ok(LazyGrid::packed(w, h, z, hash))
}

impl BakedMap {
    pub fn save(&self, dir: &Path) -> Result<()> {
        let md = dir.join("mobility");
        std::fs::create_dir_all(&md).map_err(|e| TerrainError::io(&md, e))?;
        let (w, h) = (self.elevation.z.w, self.elevation.z.h);
        let (lo, _) = self.elevation.min_max();
        let offset = libm::round(lo as f64 / ELEVATION_STEP) as i64;
        let q =
            self.elevation.z.map(|v| (libm::round(v as f64 / ELEVATION_STEP) as i64 - offset).clamp(0, 65535) as u16);
        write_layer(&dir.join("elevation.bin"), w, h, &u16_bytes(&q))?;
        write_layer(&dir.join("landcover.bin"), w, h, &self.landcover.data)?;
        write_layer(&dir.join("soil.bin"), w, h, &self.soil.data)?;
        write_layer(&dir.join("canopy.bin"), w, h, &self.canopy.data)?;
        write_layer(&dir.join("veg_density.bin"), w, h, &self.veg_density.data)?;
        let wd = self.water_depth.map(|v| libm::round(v as f64 * 100.0).clamp(0.0, 65535.0) as u16);
        write_layer(&dir.join("water_depth.bin"), w, h, &u16_bytes(&wd))?;
        let ids: Vec<u8> = self.building_id.data.iter().flat_map(|v| v.to_le_bytes()).collect();
        write_layer(&dir.join("building_id.bin"), w, h, &ids)?;
        let old = dir.join("buildings.bin"); // building heights before baker v6
        if old.exists() {
            std::fs::remove_file(&old).map_err(|e| TerrainError::io(&old, e))?;
        }
        let list = ron::ser::to_string_pretty(&self.buildings, ron::ser::PrettyConfig::default())
            .map_err(|e| TerrainError::io(dir, e))?;
        let lp = dir.join("buildings.ron");
        std::fs::write(&lp, list).map_err(|e| TerrainError::io(&lp, e))?;
        let bl = ron::to_string(&self.bridges).map_err(|e| TerrainError::io(dir, e))?;
        let bp = dir.join("bridges.ron");
        std::fs::write(&bp, bl).map_err(|e| TerrainError::io(&bp, e))?;
        for m in &self.mobility {
            let p = md.join(format!("{}.bin", m.class.id));
            match m.speed.packed_bytes() {
                Some(z) => write_packed(&p, w, h, z)?,
                None => write_layer(&p, w, h, &m.speed.data)?,
            }
        }
        write_contours(&dir.join("contours.bin"), &self.contours, &self.contour_tile_start)?;
        self.features.save(&dir.join("features"))?;
        let manifest = BakedManifest {
            map: self.manifest.clone(),
            baker_version: BAKER_VERSION,
            input_hash: self.input_hash,
            output_hash: self.output_hash(),
            elevation_offset_steps: offset,
            mobility_classes: self
                .mobility
                .iter()
                .map(|m| BakedClass {
                    id: m.class.id.clone(),
                    road_speed: m.class.road_speed,
                    cross_country_speed: m.class.cross_country_speed,
                    max_slope: m.class.max_slope,
                    fording_depth: m.class.fording_depth,
                    foot: m.class.foot,
                    mass_kg: m.class.mass_kg,
                    speed_hash: m.speed.hash(),
                })
                .collect(),
            mobility_key: self.mobility_key,
        };
        let text = ron::ser::to_string_pretty(&manifest, ron::ser::PrettyConfig::default())
            .map_err(|e| TerrainError::io(dir, e))?;
        let mp = dir.join("manifest.ron");
        std::fs::write(&mp, text).map_err(|e| TerrainError::io(&mp, e))
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let mp = dir.join("manifest.ron");
        let text = std::fs::read_to_string(&mp).map_err(|e| TerrainError::io(&mp, e))?;
        let man: BakedManifest = ron::from_str(&text).map_err(|e| TerrainError::io(&mp, e))?;
        if man.baker_version != BAKER_VERSION {
            return Err(TerrainError(format!(
                "{}: baked with baker v{}, this build is v{BAKER_VERSION}; re-bake",
                dir.display(),
                man.baker_version
            )));
        }
        let q = u16_grid(&dir.join("elevation.bin"))?;
        let z = q.map(|v| ((man.elevation_offset_steps + v as i64) as f64 * ELEVATION_STEP) as f32);
        drop(q);
        let wd = u16_grid(&dir.join("water_depth.bin"))?.map(|v| (v as f64 / 100.0) as f32);
        let lp = dir.join("buildings.ron");
        let list = std::fs::read_to_string(&lp).map_err(|e| TerrainError::io(&lp, e))?;
        let buildings: Vec<BakedBuilding> = ron::from_str(&list).map_err(|e| TerrainError::io(&lp, e))?;
        let bp = dir.join("bridges.ron");
        let bl = std::fs::read_to_string(&bp).map_err(|e| TerrainError::io(&bp, e))?;
        let bridges: Vec<BakedBridge> = ron::from_str(&bl).map_err(|e| TerrainError::io(&bp, e))?;
        // Planning rasters: verified on worker threads, then kept compressed until used.
        let md = dir.join("mobility");
        let layers: Vec<Result<LazyGrid>> = std::thread::scope(|s| {
            let jobs: Vec<_> = man
                .mobility_classes
                .iter()
                .map(|c| {
                    let p = md.join(format!("{}.bin", c.id));
                    s.spawn(move || lazy_layer(&p, c.speed_hash))
                })
                .collect();
            jobs.into_iter().map(|j| j.join().expect("layer thread")).collect()
        });
        let mut mobility = Vec::new();
        for (c, speed) in man.mobility_classes.iter().zip(layers) {
            mobility.push(MobilityLayer {
                class: MobilityClass {
                    id: c.id.clone(),
                    road_speed: c.road_speed,
                    cross_country_speed: c.cross_country_speed,
                    max_slope: c.max_slope,
                    fording_depth: c.fording_depth,
                    foot: c.foot,
                    mass_kg: c.mass_kg,
                },
                speed: speed?,
            });
        }
        let (contours, contour_tile_start) = read_contours(&dir.join("contours.bin"))?;
        let baked = Self {
            elevation: Heightfield::new(z, man.map.cell_size_m),
            landcover: u8_grid(&dir.join("landcover.bin"))?,
            soil: u8_grid(&dir.join("soil.bin"))?,
            water_depth: wd,
            building_id: u32_grid(&dir.join("building_id.bin"))?,
            buildings,
            bridges,
            canopy: u8_grid(&dir.join("canopy.bin"))?,
            veg_density: u8_grid(&dir.join("veg_density.bin"))?,
            mobility,
            mobility_key: man.mobility_key,
            contours,
            contour_tile_start,
            features: Features::load(&dir.join("features"))?,
            input_hash: man.input_hash,
            manifest: man.map,
            ice_cm: 0.0,
        };
        if baked.output_hash() != man.output_hash {
            return Err(TerrainError(format!("{}: baked package hash mismatch; re-bake", dir.display())));
        }
        Ok(baked)
    }
}

/// Contour file: line count, then per line its tile, level, kind, closed flag and points.
fn write_contours(path: &Path, lines: &[ContourLine], tile_start: &[u32]) -> Result<()> {
    let mut b = Vec::new();
    b.extend_from_slice(&(lines.len() as u32).to_le_bytes());
    b.extend_from_slice(&(tile_start.len() as u32).to_le_bytes());
    for &t in tile_start {
        b.extend_from_slice(&t.to_le_bytes());
    }
    for l in lines {
        b.extend_from_slice(&l.level.to_le_bytes());
        b.push(l.kind as u8);
        b.push(l.closed as u8);
        b.extend_from_slice(&(l.points.len() as u32).to_le_bytes());
        for p in &l.points {
            b.extend_from_slice(&p[0].to_le_bytes());
            b.extend_from_slice(&p[1].to_le_bytes());
        }
    }
    write_layer(path, lines.len(), 1, &b)
}

fn read_contours(path: &Path) -> Result<(Vec<ContourLine>, Vec<u32>)> {
    let (_, _, b) = read_layer(path)?;
    let bad = || TerrainError::io(path, "truncated contour file");
    let mut at = 0usize;
    let mut take = |n: usize| -> Result<&[u8]> {
        let s = b.get(at..at + n).ok_or_else(bad)?;
        at += n;
        Ok(s)
    };
    let f32_of = |s: &[u8]| f32::from_le_bytes(s.try_into().unwrap());
    let u32_of = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap());
    let n = u32_of(take(4)?) as usize;
    let nt = u32_of(take(4)?) as usize;
    let mut tile_start = Vec::with_capacity(nt);
    for _ in 0..nt {
        tile_start.push(u32_of(take(4)?));
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let level = f32_of(take(4)?);
        let kind = match take(1)?[0] {
            0 => ContourKind::Index,
            1 => ContourKind::Intermediate,
            _ => ContourKind::Supplementary,
        };
        let closed = take(1)?[0] != 0;
        let np = u32_of(take(4)?) as usize;
        let mut points = Vec::with_capacity(np);
        for _ in 0..np {
            let x = f32_of(take(4)?);
            let y = f32_of(take(4)?);
            points.push([x, y]);
        }
        out.push(ContourLine { level, kind, closed, points });
    }
    Ok((out, tile_start))
}

/// Index of a building class in `BuildingClass::ALL`.
fn class_index(c: sim_data::BuildingClass) -> usize {
    sim_data::BuildingClass::ALL.iter().position(|&x| x == c).expect("every class is in ALL")
}
