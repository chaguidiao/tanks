//! Side views of vehicles for the DATABASE sheet (`data/drawings/*.ron`, DESIGN.md §14 #109).
//!
//! Display only: the simulation never reads them. A vehicle has a drawing only when a public
//! side view of that type passed the scale check described in `data/drawings/README.md`; the
//! others have none, and their sheet shows the numbers alone.

use std::path::Path;
use std::sync::OnceLock;

use serde::Deserialize;
use sim_data::Confidence;

/// Lines in metres: x forward from the hull rear, z up from the ground.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    /// Vehicle ids the drawing stands for.
    pub vehicles: Vec<String>,
    /// What the reference shows, where that is narrower than the vehicle's name.
    #[serde(default)]
    pub shows: Option<String>,
    pub source: String,
    pub confidence: Confidence,
    pub notes: String,
    /// Hull (first), turret, gun and running gear.
    pub outline: Vec<Vec<[f32; 2]>>,
    /// Skirts, stowage, sights and other secondary lines.
    pub detail: Vec<Vec<[f32; 2]>>,
    pub wheels: Vec<Wheel>,
    /// Sprockets, idlers, hubs and other secondary circles.
    pub rollers: Vec<Wheel>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wheel {
    pub x: f32,
    pub z: f32,
    pub r: f32,
    /// Hidden by the skirt above this height.
    #[serde(default)]
    pub top: Option<f32>,
}

impl Wheel {
    /// The visible part of the circle as a polyline: the whole of it, or the arc below `top`.
    pub fn arcs(&self) -> Vec<Vec<[f32; 2]>> {
        use std::f32::consts::{PI, TAU};
        let (from, to) = match self.top.map(|t| (t - self.z) / self.r) {
            Some(s) if s <= -1.0 => return Vec::new(),
            // From the cut on the left, round the bottom, to the cut on the right.
            Some(s) if s < 1.0 => (PI - s.asin(), TAU + s.asin()),
            _ => (0.0, TAU),
        };
        const N: usize = 32;
        let at = |k: usize| {
            let a = from + (to - from) * k as f32 / N as f32;
            [self.x + self.r * a.cos(), self.z + self.r * a.sin()]
        };
        vec![(0..=N).map(at).collect()]
    }
}

impl Drawing {
    /// Lowest and highest x and z of everything drawn.
    pub fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        let circles = self.wheels.iter().chain(&self.rollers).flat_map(Wheel::arcs);
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in self.outline.iter().chain(&self.detail).cloned().chain(circles).flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }
}

/// Every drawing in `dir`, in file name order.
pub fn load(dir: &Path) -> Result<Vec<Drawing>, String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ron"))
        .collect();
    files.sort();
    files.iter().map(|p| sim_data::load_ron(p).map_err(|e| e.to_string())).collect()
}

/// The drawing of a vehicle, if it has one. A workshop configuration (`<base>~<config>`) finds
/// its base vehicle's.
pub fn of(vehicle: &str) -> Option<&'static Drawing> {
    static ALL: OnceLock<Vec<Drawing>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let Some(dir) = sim_data::find_data_dir() else { return Vec::new() };
        load(&dir.join("drawings")).unwrap_or_else(|e| {
            eprintln!("warning: vehicle drawings not loaded: {e}");
            Vec::new()
        })
    });
    let base = vehicle.split('~').next().unwrap_or(vehicle);
    all.iter().find(|d| d.vehicles.iter().any(|v| v == base))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    #[test]
    fn drawings_name_known_vehicles_once_and_carry_a_source() {
        let ds = sim_data::DataSet::load(&data()).unwrap();
        let all = load(&data().join("drawings")).unwrap();
        assert!(!all.is_empty());
        let mut seen = std::collections::BTreeSet::new();
        for d in &all {
            assert!(!d.vehicles.is_empty() && !d.source.is_empty() && !d.notes.is_empty());
            for id in &d.vehicles {
                assert!(ds.vehicle(id).is_some(), "unknown vehicle {id}");
                assert!(seen.insert(id.clone()), "{id} is drawn twice");
            }
        }
    }

    #[test]
    fn drawings_agree_with_the_vehicle_dimensions() {
        let ds = sim_data::DataSet::load(&data()).unwrap();
        for d in load(&data().join("drawings")).unwrap() {
            let xs = d.outline[0].iter().map(|p| p[0]);
            let hull = f64::from(xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min));
            let (lo, hi) = d.bounds();
            for id in &d.vehicles {
                let dim = &ds.vehicle(id).unwrap().dimensions;
                // The M88A2's length includes the spade and boom, outside its hull outline.
                let r = hull / dim.hull_length_m.get();
                assert!((0.78..1.08).contains(&r), "{id}: hull {hull:.2} m");
                assert!((-0.15..0.15).contains(&lo[1]), "{id}: stands at {} m", lo[1]);
                let h = f64::from(hi[1]) / dim.height_m.get();
                assert!((0.95..1.7).contains(&h), "{id}: {:.2} m high", hi[1]);
            }
        }
    }

    #[test]
    fn a_skirt_hides_the_top_of_a_wheel() {
        let w = Wheel { x: 1.0, z: 0.4, r: 0.4, top: Some(0.5) };
        let p = w.arcs().concat();
        let top = p.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        let low = p.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        assert!((top - 0.5).abs() < 1e-4 && low.abs() < 0.01, "{low}..{top}");
        assert!(Wheel { top: Some(-0.1), ..w }.arcs().is_empty());
        let whole = Wheel { top: None, ..w }.arcs().concat();
        assert!((whole.iter().map(|p| p[1]).fold(f32::MIN, f32::max) - 0.8).abs() < 0.01);
    }
}
