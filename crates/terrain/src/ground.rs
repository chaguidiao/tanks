//! The ground surface used for sight lines and vehicle placement: baked elevation plus
//! procedural micro-relief (TERRAIN.md §2.1) and land-cover canopy for vegetation.

use sim_data::TerrainData;

use crate::{BakedMap, micro};

/// Per-class values cached from the land-cover table.
#[derive(Debug, Clone)]
struct ClassInfo {
    micro: f64,
    k: f64,
}

pub struct Ground<'a> {
    pub map: &'a BakedMap,
    classes: Vec<ClassInfo>,
    seed: u64,
    /// Run-time building damage (TODO D4 prototype): per building (`BakedBuilding::id` - 1),
    /// the share of its height still standing (1 = intact, rubble lower). `None` = the baked map.
    standing: Option<&'a [f32]>,
}

impl<'a> Ground<'a> {
    pub fn new(map: &'a BakedMap, td: &TerrainData) -> Self {
        let classes = td
            .landcover
            .iter()
            .map(|l| ClassInfo { micro: l.micro_relief_m.get(), k: l.attenuation_per_m.get() })
            .collect();
        Self { map, classes, seed: map.manifest.seed, standing: None }
    }

    /// With building damage if there is any (`standing` empty: the baked heights).
    pub fn with_standing_if(self, standing: &'a [f32]) -> Self {
        if standing.is_empty() { self } else { self.with_standing(standing) }
    }

    /// The same ground with run-time building damage applied (TODO D4 prototype).
    pub fn with_standing(mut self, standing: &'a [f32]) -> Self {
        self.standing = Some(standing);
        self
    }

    fn class(&self, x: f64, y: f64) -> &ClassInfo {
        let (i, j) = self.map.elevation.cell_of(x, y);
        let id = self.map.landcover.get(i, j) as usize;
        &self.classes[id.min(self.classes.len() - 1)]
    }

    /// Macro relief only (fast; used far from the ends of a sight line).
    #[inline]
    pub fn macro_height(&self, x: f64, y: f64) -> f64 {
        self.map.elevation.height(x, y)
    }

    /// Bare-earth height including micro-relief.
    pub fn height(&self, x: f64, y: f64) -> f64 {
        self.macro_height(x, y) + micro::h_micro(x, y, self.seed, self.class(x, y).micro)
    }

    /// Building height above ground at a point (0 if none).
    pub fn building(&self, x: f64, y: f64) -> f64 {
        let (i, j) = self.map.elevation.cell_of(x, y);
        match self.standing {
            None => self.map.building_height_at(i, j) as f64,
            Some(s) => match self.map.building_id.get(i, j) {
                0 => 0.0,
                id => {
                    let k = id as usize - 1;
                    self.map.buildings.get(k).map_or(0.0, |b| b.height_m * s.get(k).copied().unwrap_or(1.0)) as f64
                }
            },
        }
    }

    /// (canopy height above ground, attenuation per metre) at a point: the baked canopy and
    /// density rasters (TODO H4) on the class's attenuation.
    pub fn canopy(&self, x: f64, y: f64) -> (f64, f64) {
        let (i, j) = self.map.elevation.cell_of(x, y);
        let k = self.map.canopy.idx(i, j);
        let c = &self.classes[(self.map.landcover.data[k] as usize).min(self.classes.len() - 1)];
        let density = self.map.veg_density.data[k] as f64 / 255.0;
        (self.map.canopy.data[k] as f64 * crate::bake::CANOPY_STEP, c.k * density)
    }
}
