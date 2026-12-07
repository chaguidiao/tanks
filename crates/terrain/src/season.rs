//! Seasons on a baked map (TODO H5, TERRAIN.md §5.2, §5.8): the scenario's month sets the water
//! level and the ice on rivers and lakes. Applied once, when a scenario starts, to the sim's
//! copy of the map (no re-bake): water depth is scaled and the planning rasters are recomputed
//! on the water cells.
//!
//! Ice: Gold's formula, P = A·h² (`SeasonData`). Where the water is too deep to ford and the ice
//! carries a class, the class crosses at the ice speed. Daylight by date is not here: the sim's
//! weather already takes the sun's elevation from the date and latitude.

use sim_data::TerrainData;

use crate::BakedMap;
use crate::mobility::{self, MobilityClass};

/// Water state for one scenario.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterState {
    /// Factor on baked water depth (1 = as baked).
    pub level: f64,
    pub ice_cm: f64,
}

impl Default for WaterState {
    fn default() -> Self {
        Self { level: 1.0, ice_cm: 0.0 }
    }
}

impl WaterState {
    /// From the climate table for a month (1–12) with the scenario's overrides.
    pub fn for_month(
        td: &TerrainData,
        climate: Option<&str>,
        month: u8,
        ice_cm: Option<f64>,
        level: Option<f64>,
    ) -> Result<Self, String> {
        let c = td.seasons.climate(climate).ok_or_else(|| format!("unknown climate '{}'", climate.unwrap_or("")))?;
        let m = (month.clamp(1, 12) - 1) as usize;
        Ok(Self { level: level.unwrap_or(c.water_level[m]), ice_cm: ice_cm.unwrap_or(c.ice_cm[m]) })
    }

    pub fn is_neutral(&self) -> bool {
        self.level == 1.0 && self.ice_cm <= 0.0
    }
}

/// Load (kg) a class puts on the ice: its mass, or one soldier for the foot class.
pub fn ice_load_kg(class: &MobilityClass, td: &TerrainData) -> f64 {
    if class.foot { td.seasons.foot_load_kg.get() } else { class.mass_kg }
}

/// Terrain speed cap (m/s) with ice: water too deep to ford is crossed on ice that carries the
/// class, at the ice speed.
pub fn cap(class: &MobilityClass, td: &TerrainData, landcover: u8, water_depth: f32, ice_cm: f32) -> f64 {
    if water_depth as f64 > class.fording_depth
        && ice_cm > 0.0
        && ice_cm as f64 >= td.seasons.ice_needed_cm(ice_load_kg(class, td))
    {
        return class.cross_country_speed * td.seasons.ice_speed_factor.get();
    }
    mobility::terrain_cap(class, td, landcover, water_depth)
}

/// Apply a water state to a map: scale the depth of water cells, set the ice, and recompute the
/// planning rasters on water cells (bridges and buildings keep their closures). `used` picks the
/// classes whose rasters are recomputed (the others are left as baked and stay compressed).
pub fn apply(map: &mut BakedMap, td: &TerrainData, st: WaterState, used: impl Fn(&str) -> bool) {
    if st.is_neutral() {
        return;
    }
    map.ice_cm = st.ice_cm as f32;
    let mut cells = Vec::new();
    for (k, d) in map.water_depth.data.iter_mut().enumerate() {
        if *d > 0.0 {
            *d = (libm::round(*d as f64 * st.level * 100.0) / 100.0).max(0.01) as f32;
            cells.push(k);
        }
    }
    let w = map.water_depth.w;
    for l in map.mobility.iter_mut().filter(|l| used(&l.class.id)) {
        let mut g = (*l.speed).clone();
        for &k in &cells {
            if map.building_id.data[k] != 0 {
                continue;
            }
            let (i, j) = (k % w, k / w);
            let c = cap(&l.class, td, map.landcover.data[k], map.water_depth.data[k], map.ice_cm);
            g.data[k] = mobility::quantise(c * mobility::slope_factor(&l.class, map.elevation.node_slope(i, j)));
        }
        l.speed = crate::lazy::LazyGrid::new(g);
    }
}
