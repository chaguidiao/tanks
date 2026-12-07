//! Authoring package (TERRAIN.md §2.2): the editable source of truth.
//!
//! ```text
//! maps/<id>/map.toml            manifest
//! maps/<id>/recipe.ron          generator recipe (if generated)
//! maps/<id>/rasters/*.tif       GeoTIFF layers
//! maps/<id>/features/*.geojson  vector features
//! ```

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::hash::StableHasher;
use crate::{Features, Grid, Heightfield, Result, TerrainError, geotiff};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapManifest {
    pub id: String,
    pub name: String,
    pub width_cells: usize,
    pub height_cells: usize,
    pub cell_size_m: f64,
    pub seed: u64,
    /// Preset name of the recipe that generated the map, if any.
    #[serde(default)]
    pub recipe: Option<String>,
}

impl MapManifest {
    pub fn width_m(&self) -> f64 {
        self.width_cells as f64 * self.cell_size_m
    }
    pub fn height_m(&self) -> f64 {
        self.height_cells as f64 * self.cell_size_m
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuthoringPackage {
    pub manifest: MapManifest,
    /// Raw recipe text (RON), kept verbatim so regeneration is reproducible.
    pub recipe_ron: Option<String>,
    /// Generated or imported bare earth (m).
    pub elevation_base: Grid<f32>,
    /// Sum of editor brush deltas (m). Non-destructive: the base is never modified by brushes.
    pub edit_height: Grid<f32>,
    /// Land-cover class ids (`data/terrain/landcover.ron`).
    pub landcover: Grid<u8>,
    /// Soil class ids (`data/terrain/soils.ron`).
    pub soil: Grid<u8>,
    /// Base wetness 0–255.
    pub moisture: Grid<u8>,
    /// Optional canopy-height override (TERRAIN.md §2.2, `canopy_height.tif`), in
    /// `bake::CANOPY_STEP` units; 0 keeps the land-cover class's canopy height.
    pub canopy_height: Option<Grid<u8>>,
    /// Optional vegetation density (`veg_density.tif`), 0–255: scales the class's attenuation
    /// (255 = the class value). Absent = 255 everywhere.
    pub veg_density: Option<Grid<u8>>,
    pub features: Features,
}

impl AuthoringPackage {
    pub fn new_flat(manifest: MapManifest, height: f32) -> Self {
        let (w, h) = (manifest.width_cells, manifest.height_cells);
        Self {
            manifest,
            recipe_ron: None,
            elevation_base: Grid::new(w, h, height),
            edit_height: Grid::new(w, h, 0.0),
            landcover: Grid::new(w, h, 0),
            soil: Grid::new(w, h, 0),
            moisture: Grid::new(w, h, 96),
            canopy_height: None,
            veg_density: None,
            features: Features::default(),
        }
    }

    /// Bare earth plus brush edits (before features are carved at bake time).
    pub fn edited_elevation(&self) -> Heightfield {
        let mut z = self.elevation_base.clone();
        for (a, b) in z.data.iter_mut().zip(&self.edit_height.data) {
            *a += *b;
        }
        Heightfield::new(z, self.manifest.cell_size_m)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let rd = dir.join("rasters");
        std::fs::create_dir_all(&rd).map_err(|e| TerrainError::io(&rd, e))?;
        let text = toml::to_string_pretty(&self.manifest).map_err(|e| TerrainError::io(dir, e))?;
        let mp = dir.join("map.toml");
        std::fs::write(&mp, text).map_err(|e| TerrainError::io(&mp, e))?;
        if let Some(r) = &self.recipe_ron {
            let rp = dir.join("recipe.ron");
            std::fs::write(&rp, r).map_err(|e| TerrainError::io(&rp, e))?;
        }
        let c = self.manifest.cell_size_m;
        geotiff::write_f32(&rd.join("elevation_base.tif"), &self.elevation_base, c)?;
        geotiff::write_f32(&rd.join("edit_height.tif"), &self.edit_height, c)?;
        geotiff::write_u8(&rd.join("landcover.tif"), &self.landcover, c)?;
        geotiff::write_u8(&rd.join("soil.tif"), &self.soil, c)?;
        geotiff::write_u8(&rd.join("moisture.tif"), &self.moisture, c)?;
        for (name, g) in [("canopy_height.tif", &self.canopy_height), ("veg_density.tif", &self.veg_density)] {
            let p = rd.join(name);
            match g {
                Some(g) => geotiff::write_u8(&p, g, c)?,
                None if p.exists() => std::fs::remove_file(&p).map_err(|e| TerrainError::io(&p, e))?,
                None => {}
            }
        }
        self.features.save(&dir.join("features"))
    }

    /// Only the manifest (`map.toml`), without the rasters.
    pub fn load_manifest(dir: &Path) -> Result<MapManifest> {
        let mp = dir.join("map.toml");
        let text = std::fs::read_to_string(&mp).map_err(|e| TerrainError::io(&mp, e))?;
        toml::from_str(&text).map_err(|e| TerrainError::io(&mp, e))
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let manifest = Self::load_manifest(dir)?;
        let recipe_ron = std::fs::read_to_string(dir.join("recipe.ron")).ok();
        let rd = dir.join("rasters");
        let optional = |name: &str| -> Result<Option<Grid<u8>>> {
            let p = rd.join(name);
            if p.exists() { geotiff::read_u8(&p).map(Some) } else { Ok(None) }
        };
        let pkg = Self {
            recipe_ron,
            elevation_base: geotiff::read_f32(&rd.join("elevation_base.tif"))?,
            edit_height: geotiff::read_f32(&rd.join("edit_height.tif"))?,
            landcover: geotiff::read_u8(&rd.join("landcover.tif"))?,
            soil: geotiff::read_u8(&rd.join("soil.tif"))?,
            moisture: geotiff::read_u8(&rd.join("moisture.tif"))?,
            canopy_height: optional("canopy_height.tif")?,
            veg_density: optional("veg_density.tif")?,
            features: Features::load(&dir.join("features"))?,
            manifest,
        };
        let (w, h) = (pkg.manifest.width_cells, pkg.manifest.height_cells);
        for (name, gw, gh) in [
            ("elevation_base", pkg.elevation_base.w, pkg.elevation_base.h),
            ("edit_height", pkg.edit_height.w, pkg.edit_height.h),
            ("landcover", pkg.landcover.w, pkg.landcover.h),
            ("soil", pkg.soil.w, pkg.soil.h),
            ("moisture", pkg.moisture.w, pkg.moisture.h),
        ]
        .into_iter()
        .chain(pkg.canopy_height.as_ref().map(|g| ("canopy_height", g.w, g.h)))
        .chain(pkg.veg_density.as_ref().map(|g| ("veg_density", g.w, g.h)))
        {
            if (gw, gh) != (w, h) {
                return Err(TerrainError(format!("{name}: raster is {gw}x{gh}, manifest says {w}x{h}")));
            }
        }
        Ok(pkg)
    }

    /// Hash of everything the baker reads.
    pub fn input_hash(&self) -> u64 {
        let mut h = StableHasher::new();
        let m = &self.manifest;
        h.str(&m.id);
        h.u64(m.width_cells as u64);
        h.u64(m.height_cells as u64);
        h.f64(m.cell_size_m);
        h.u64(m.seed);
        for g in [&self.elevation_base, &self.edit_height] {
            for &v in &g.data {
                h.f32(v);
            }
        }
        for g in [&self.landcover, &self.soil, &self.moisture] {
            h.write(&g.data);
        }
        // Optional layers and feature kinds added after the first baker versions hash only when
        // present, so packages without them keep their hash.
        for (tag, g) in [(1u8, &self.canopy_height), (2, &self.veg_density)] {
            if let Some(g) = g {
                h.u8(tag);
                h.write(&g.data);
            }
        }
        let f = &self.features;
        for r in &f.rivers {
            h.u32(r.id);
            r.points.iter().for_each(|p| {
                h.f64(p[0]);
                h.f64(p[1])
            });
            r.props.width_m.iter().chain(&r.props.depth_m).for_each(|&v| h.f32(v));
        }
        for r in &f.roads {
            h.u32(r.id);
            r.points.iter().for_each(|p| {
                h.f64(p[0]);
                h.f64(p[1])
            });
            h.u8(r.props.class as u8);
            h.f32(r.props.width_m);
        }
        for b in &f.buildings {
            h.u32(b.id);
            b.ring.iter().for_each(|p| {
                h.f64(p[0]);
                h.f64(p[1])
            });
            h.f32(b.props.height_m);
            h.u8(b.props.class as u8);
        }
        for r in &f.forests {
            h.u32(r.id);
            r.ring.iter().for_each(|p| {
                h.f64(p[0]);
                h.f64(p[1])
            });
            h.u8(r.props.kind as u8);
            h.f32(r.props.height_m);
        }
        for b in &f.bridges {
            h.u32(b.id);
            b.points.iter().for_each(|p| {
                h.f64(p[0]);
                h.f64(p[1])
            });
            h.f32(b.props.mlc);
        }
        for f in &f.fords {
            h.u32(f.id);
            h.f64(f.at[0]);
            h.f64(f.at[1]);
            h.f32(f.props.depth_m);
            h.u8(f.props.bottom as u8);
        }
        for l in &f.lakes {
            h.u32(l.id);
            for p in &l.ring {
                h.f64(p[0]);
                h.f64(p[1]);
            }
            h.f32(l.props.level_m);
        }
        for r in &f.railways {
            h.u32(r.id);
            for p in &r.points {
                h.f64(p[0]);
                h.f64(p[1]);
            }
            h.u8(r.props.tracks);
        }
        for r in &f.power_lines {
            h.u32(r.id);
            for p in &r.points {
                h.f64(p[0]);
                h.f64(p[1]);
            }
            h.f32(r.props.wire_height_m);
            h.f32(r.props.pylon_height_m);
        }
        h.finish()
    }
}
