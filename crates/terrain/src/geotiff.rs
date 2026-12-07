//! Single-band GeoTIFF read/write (pure Rust via the `tiff` crate). Rasters carry
//! ModelPixelScale + ModelTiepoint tags so GIS tools (QGIS) place them correctly in the local
//! metric frame. TIFF row 0 is the northern row; our grids store row 0 in the south.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::encoder::{Compression, DeflateLevel, TiffEncoder, colortype};
use tiff::tags::Tag;

use crate::{Grid, Result, TerrainError};

fn flip_rows<T: Copy>(g: &Grid<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(g.data.len());
    for j in (0..g.h).rev() {
        out.extend_from_slice(&g.data[j * g.w..(j + 1) * g.w]);
    }
    out
}

fn unflip<T: Copy>(w: usize, h: usize, data: Vec<T>) -> Grid<T> {
    let mut out = Vec::with_capacity(data.len());
    for j in (0..h).rev() {
        out.extend_from_slice(&data[j * w..(j + 1) * w]);
    }
    Grid::from_vec(w, h, out)
}

macro_rules! write_impl {
    ($name:ident, $t:ty, $ct:ty) => {
        pub fn $name(path: &Path, g: &Grid<$t>, cell: f64) -> Result<()> {
            let f = File::create(path).map_err(|e| TerrainError::io(path, e))?;
            let err = |e: tiff::TiffError| TerrainError::io(path, e);
            let mut enc = TiffEncoder::new(BufWriter::new(f))
                .map_err(err)?
                .with_compression(Compression::Deflate(DeflateLevel::Balanced));
            let mut img = enc.new_image::<$ct>(g.w as u32, g.h as u32).map_err(err)?;
            let top = g.h as f64 * cell;
            img.encoder().write_tag(Tag::ModelPixelScaleTag, &[cell, cell, 0.0][..]).map_err(err)?;
            img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, 0.0, top, 0.0][..]).map_err(err)?;
            img.write_data(&flip_rows(g)).map_err(err)
        }
    };
}

write_impl!(write_f32, f32, colortype::Gray32Float);
write_impl!(write_u8, u8, colortype::Gray8);

fn open(path: &Path) -> Result<Decoder<File>> {
    let f = File::open(path).map_err(|e| TerrainError::io(path, e))?;
    Ok(Decoder::new(f).map_err(|e| TerrainError::io(path, e))?.with_limits(Limits::unlimited()))
}

pub fn read_f32(path: &Path) -> Result<Grid<f32>> {
    let mut d = open(path)?;
    let (w, h) = d.dimensions().map_err(|e| TerrainError::io(path, e))?;
    match d.read_image().map_err(|e| TerrainError::io(path, e))? {
        DecodingResult::F32(v) => Ok(unflip(w as usize, h as usize, v)),
        _ => Err(TerrainError::io(path, "expected float32 raster")),
    }
}

pub fn read_u8(path: &Path) -> Result<Grid<u8>> {
    let mut d = open(path)?;
    let (w, h) = d.dimensions().map_err(|e| TerrainError::io(path, e))?;
    match d.read_image().map_err(|e| TerrainError::io(path, e))? {
        DecodingResult::U8(v) => Ok(unflip(w as usize, h as usize, v)),
        _ => Err(TerrainError::io(path, "expected uint8 raster")),
    }
}

/// Where a georeferenced raster sits (TERRAIN.md §7): the outer edges of its pixels in the
/// file's projected CRS, and the pixel size (area pixels, GeoTIFF RasterPixelIsArea).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoRef {
    pub west: f64,
    pub north: f64,
    pub pixel_x: f64,
    pub pixel_y: f64,
}

/// A float32 raster with its placement (ModelTiepoint + ModelPixelScale) and its no-data value
/// (GDAL_NODATA tag 42113), as national DEM tiles ship (e.g. NRW DGM1: LZW, 1 m, -9999).
/// Rows are returned south first, like every grid here.
pub fn read_f32_georef(path: &Path) -> Result<(Grid<f32>, GeoRef, Option<f32>)> {
    let mut d = open(path)?;
    let err = |e: tiff::TiffError| TerrainError::io(path, e);
    let (w, h) = d.dimensions().map_err(err)?;
    let scale = d.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(err)?;
    let tie = d.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(err)?;
    if scale.len() < 2 || tie.len() < 6 {
        return Err(TerrainError::io(path, "missing ModelPixelScale/ModelTiepoint"));
    }
    let (px, py) = (scale[0], scale[1]);
    // Tiepoint: raster (I, J) maps to model (X, Y).
    let geo = GeoRef { west: tie[3] - tie[0] * px, north: tie[4] + tie[1] * py, pixel_x: px, pixel_y: py };
    let nodata = d
        .get_tag_ascii_string(Tag::Unknown(42113))
        .ok()
        .and_then(|s| s.trim_matches(char::from(0)).trim().parse::<f32>().ok());
    let g = match d.read_image().map_err(err)? {
        DecodingResult::F32(v) => unflip(w as usize, h as usize, v),
        _ => return Err(TerrainError::io(path, "expected float32 raster")),
    };
    Ok((g, geo, nodata))
}

/// Any single-band georeferenced raster as float32 (uint8, int16, uint16, float32 or float64
/// samples), with its placement, no-data value and whether its model space is geographic
/// (GeoKeyDirectory GTModelTypeGeoKey = 2: x = longitude, y = latitude in degrees, as ESA
/// WorldCover and global canopy-height tiles ship) rather than projected. For import sources
/// (TERRAIN.md §7) such as land-cover classes and canopy heights.
pub fn read_any_georef(path: &Path) -> Result<(Grid<f32>, GeoRef, Option<f32>, bool)> {
    let mut d = open(path)?;
    let err = |e: tiff::TiffError| TerrainError::io(path, e);
    let (w, h) = d.dimensions().map_err(err)?;
    let scale = d.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(err)?;
    let tie = d.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(err)?;
    if scale.len() < 2 || tie.len() < 6 {
        return Err(TerrainError::io(path, "missing ModelPixelScale/ModelTiepoint"));
    }
    let (px, py) = (scale[0], scale[1]);
    let geo = GeoRef { west: tie[3] - tie[0] * px, north: tie[4] + tie[1] * py, pixel_x: px, pixel_y: py };
    // GeoKeyDirectory: header of 4 shorts, then keys of 4 shorts (id, location, count, value).
    let geographic = d
        .get_tag_u16_vec(Tag::Unknown(34735))
        .ok()
        .is_some_and(|k| k.as_chunks::<4>().0.iter().skip(1).any(|e| e[0] == 1024 && e[1] == 0 && e[3] == 2));
    let nodata = d
        .get_tag_ascii_string(Tag::Unknown(42113))
        .ok()
        .and_then(|s| s.trim_matches(char::from(0)).trim().parse::<f32>().ok());
    let v: Vec<f32> = match d.read_image().map_err(err)? {
        DecodingResult::U8(v) => v.into_iter().map(f32::from).collect(),
        DecodingResult::U16(v) => v.into_iter().map(f32::from).collect(),
        DecodingResult::I16(v) => v.into_iter().map(f32::from).collect(),
        DecodingResult::F32(v) => v,
        DecodingResult::F64(v) => v.into_iter().map(|x| x as f32).collect(),
        _ => return Err(TerrainError::io(path, "unsupported sample type")),
    };
    Ok((unflip(w as usize, h as usize, v), geo, nodata, geographic))
}

/// Write a uint8 raster placed at `geo`; `geographic` marks degrees of longitude and latitude
/// (GTModelTypeGeoKey 2, WGS 84) instead of a projected CRS. For import fixtures.
pub fn write_u8_georef(path: &Path, g: &Grid<u8>, geo: GeoRef, geographic: bool) -> Result<()> {
    let f = File::create(path).map_err(|e| TerrainError::io(path, e))?;
    let err = |e: tiff::TiffError| TerrainError::io(path, e);
    let mut enc = TiffEncoder::new(BufWriter::new(f))
        .map_err(err)?
        .with_compression(Compression::Deflate(DeflateLevel::Balanced));
    let mut img = enc.new_image::<colortype::Gray8>(g.w as u32, g.h as u32).map_err(err)?;
    img.encoder().write_tag(Tag::ModelPixelScaleTag, &[geo.pixel_x, geo.pixel_y, 0.0][..]).map_err(err)?;
    img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, geo.west, geo.north, 0.0][..]).map_err(err)?;
    if geographic {
        // Version 1.1.0, one key: GTModelTypeGeoKey = ModelTypeGeographic; GeographicType 4326.
        let keys: [u16; 12] = [1, 1, 0, 2, 1024, 0, 1, 2, 2048, 0, 1, 4326];
        img.encoder().write_tag(Tag::Unknown(34735), &keys[..]).map_err(err)?;
    }
    img.write_data(&flip_rows(g)).map_err(err)
}

/// Write a float32 raster placed at `geo` (LZW is not written; deflate). For import fixtures.
pub fn write_f32_georef(path: &Path, g: &Grid<f32>, geo: GeoRef, nodata: Option<f32>) -> Result<()> {
    let f = File::create(path).map_err(|e| TerrainError::io(path, e))?;
    let err = |e: tiff::TiffError| TerrainError::io(path, e);
    let mut enc = TiffEncoder::new(BufWriter::new(f))
        .map_err(err)?
        .with_compression(Compression::Deflate(DeflateLevel::Balanced));
    let mut img = enc.new_image::<colortype::Gray32Float>(g.w as u32, g.h as u32).map_err(err)?;
    img.encoder().write_tag(Tag::ModelPixelScaleTag, &[geo.pixel_x, geo.pixel_y, 0.0][..]).map_err(err)?;
    img.encoder().write_tag(Tag::ModelTiepointTag, &[0.0, 0.0, 0.0, geo.west, geo.north, 0.0][..]).map_err(err)?;
    if let Some(v) = nodata {
        img.encoder().write_tag(Tag::Unknown(42113), format!("{v}").as_str()).map_err(err)?;
    }
    img.write_data(&flip_rows(g)).map_err(err)
}
