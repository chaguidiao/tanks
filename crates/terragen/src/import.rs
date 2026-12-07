//! Real-world import (TERRAIN.md §7, TODO H1): a DEM in GeoTIFF tiles plus an OpenStreetMap
//! extract → an authoring package, the same format the generator and the editor write. No GDAL:
//! GeoTIFF tiles are read with the `tiff` crate (float32, deflate or LZW, ModelTiepoint +
//! ModelPixelScale in a UTM CRS), OSM XML with the small reader below, and WGS84 positions are
//! projected to UTM here (Karney 2011 / Krüger series).
//!
//! The map frame is the bounding box in the DEM's UTM zone: x = E − E₀, y = N − N₀. Elevation is
//! the mean of the DEM pixels in each map cell. OSM ways become features (roads, rivers, lakes,
//! forests, buildings, railways, fords) and land-cover polygons; soil and moisture come from the
//! terrain (stage 5 rules). Bridges come from the baker (roads over water, class by road class).
//! DEM pixels coarser than a map cell (e.g. 30 m Copernicus GLO-30) are interpolated bilinearly.
//! Optional rasters: land-cover classes (ESA WorldCover codes, mapped by
//! `data/terrain/import.ron`) under the OSM areas, and canopy height (a canopy-height product
//! such as ETH Global Canopy Height, or a surface model minus the DEM) for forest stands and
//! vegetated cells. Rasters may be projected (the DEM's UTM zone) or geographic (WGS 84).
//! Not read: OSM relations other than multipolygon outer rings, `width` on roads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sim_data::TerrainData;
use terrain::features::{
    Building, BuildingProps, Ford, FordBottom, FordProps, Forest, ForestKind, ForestProps, Lake, LakeProps, PowerLine,
    PowerLineProps, RailProps, Railway, River, RiverProps, Road, RoadClass, RoadProps,
};
use terrain::{AuthoringPackage, Grid, Heightfield, MapManifest, Vec2, geotiff, raster};

pub use sim_data::BuildingClass;

/// What to import.
#[derive(Debug, Clone)]
pub struct ImportSpec {
    pub id: String,
    pub name: String,
    /// Map bounds in the DEM's projected CRS (UTM metres): `[E₀, N₀, E₁, N₁]`.
    pub bbox: [f64; 4],
    /// UTM zone of the DEM (northern hemisphere).
    pub zone: u32,
    pub cell_m: f64,
    pub dem: Vec<PathBuf>,
    pub osm: Option<PathBuf>,
    /// Land-cover class tiles (source codes, e.g. ESA WorldCover), projected or geographic.
    pub landcover: Vec<PathBuf>,
    /// Source class code → our land-cover class name (`data/terrain/import.ron`).
    pub class_map: Vec<(u8, String)>,
    /// Canopy-height tiles (m above ground), projected or geographic.
    pub canopy: Vec<PathBuf>,
    /// Surface-model tiles (DSM) in the DEM's CRS: canopy height = DSM − DEM.
    pub dsm: Vec<PathBuf>,
}

impl ImportSpec {
    /// A DEM-only import of `bbox` (4 m cells, zone 32); fill the other fields as needed.
    pub fn new(id: &str, bbox: [f64; 4], dem: Vec<PathBuf>) -> ImportSpec {
        ImportSpec {
            id: id.to_owned(),
            name: id.to_owned(),
            bbox,
            zone: 32,
            cell_m: 4.0,
            dem,
            osm: None,
            landcover: Vec::new(),
            class_map: Vec::new(),
            canopy: Vec::new(),
            dsm: Vec::new(),
        }
    }
}

/// The land-cover class table of `data/terrain/import.ron`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ImportTables {
    /// ESA WorldCover 2021 v200 class code → land-cover class name.
    pub worldcover: Vec<(u8, String)>,
}

impl ImportTables {
    pub fn load(data_dir: &Path) -> Result<ImportTables, String> {
        let p = data_dir.join("terrain/import.ron");
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        ron::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
    }
}

// --- projection ---------------------------------------------------------------------------

/// GRS80 (ETRS89; WGS84 differs by 0.1 mm in the flattening).
const A_AXIS: f64 = 6_378_137.0;
const FLAT: f64 = 1.0 / 298.257_222_101;
const K0: f64 = 0.9996;

/// WGS84/ETRS89 latitude and longitude (degrees) → UTM easting and northing (m), northern
/// hemisphere. Krüger's series to n³ (Karney 2011, eq. 7–11): millimetre accuracy within a
/// zone.
pub fn utm_forward(lat: f64, lon: f64, zone: u32) -> Vec2 {
    let n = FLAT / (2.0 - FLAT);
    let a = A_AXIS / (1.0 + n) * (1.0 + n * n / 4.0 + n.powi(4) / 64.0);
    let al = [
        n / 2.0 - 2.0 * n * n / 3.0 + 5.0 * n.powi(3) / 16.0,
        13.0 * n * n / 48.0 - 3.0 * n.powi(3) / 5.0,
        61.0 * n.powi(3) / 240.0,
    ];
    let lon0 = (zone as f64 * 6.0 - 183.0).to_radians();
    let (phi, lam) = (lat.to_radians(), lon.to_radians() - lon0);
    let e = 2.0 * n.sqrt() / (1.0 + n);
    let t = (phi.sin().atanh() - e * (e * phi.sin()).atanh()).sinh();
    let xi = t.atan2(lam.cos());
    let eta = (lam.sin() / (1.0 + t * t).sqrt()).atanh();
    let (mut x, mut y) = (eta, xi);
    for (j, c) in al.iter().enumerate() {
        let k = 2.0 * (j + 1) as f64;
        x += c * (k * xi).cos() * (k * eta).sinh();
        y += c * (k * xi).sin() * (k * eta).cosh();
    }
    [500_000.0 + K0 * a * x, K0 * a * y]
}

/// UTM → latitude, longitude (degrees), by Newton iteration on `utm_forward`.
pub fn utm_inverse(e: f64, n: f64, zone: u32) -> Vec2 {
    let mut lat = n / 111_000.0;
    let mut lon = zone as f64 * 6.0 - 183.0 + (e - 500_000.0) / (111_320.0 * lat.to_radians().cos());
    for _ in 0..8 {
        let p = utm_forward(lat, lon, zone);
        let d = 1e-6;
        let pa = utm_forward(lat + d, lon, zone);
        let po = utm_forward(lat, lon + d, zone);
        let j = [[(pa[0] - p[0]) / d, (po[0] - p[0]) / d], [(pa[1] - p[1]) / d, (po[1] - p[1]) / d]];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        let (de, dn) = (e - p[0], n - p[1]);
        lat += (j[1][1] * de - j[0][1] * dn) / det;
        lon += (-j[1][0] * de + j[0][0] * dn) / det;
    }
    [lat, lon]
}

// --- OSM XML ------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Osm {
    /// Node id → (lat, lon).
    pub nodes: BTreeMap<i64, Vec2>,
    pub node_tags: Vec<(i64, BTreeMap<String, String>)>,
    pub ways: Vec<OsmWay>,
    pub relations: Vec<OsmRelation>,
}

#[derive(Debug, Default)]
pub struct OsmWay {
    pub id: i64,
    pub nodes: Vec<i64>,
    pub tags: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct OsmRelation {
    pub id: i64,
    /// Way members: (way id, role).
    pub ways: Vec<(i64, String)>,
    pub tags: BTreeMap<String, String>,
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    s.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Attributes of one start tag (`body` is the text between `<name` and `>`).
fn attrs(body: &str) -> BTreeMap<&str, String> {
    let mut out = BTreeMap::new();
    let b = body.as_bytes();
    let mut k = 0;
    while k < b.len() {
        while k < b.len() && (b[k].is_ascii_whitespace() || b[k] == b'/') {
            k += 1;
        }
        let ks = k;
        while k < b.len() && b[k] != b'=' && !b[k].is_ascii_whitespace() {
            k += 1;
        }
        let key = &body[ks..k];
        while k < b.len() && b[k] != b'"' && b[k] != b'\'' {
            k += 1;
        }
        if k >= b.len() {
            break;
        }
        let q = b[k];
        k += 1;
        let vs = k;
        while k < b.len() && b[k] != q {
            k += 1;
        }
        out.insert(key, unescape(&body[vs..k.min(b.len())]));
        k += 1;
    }
    out
}

enum Open {
    None,
    Node(i64),
    Way(OsmWay),
    Rel(OsmRelation),
}

/// Read an OSM XML document (API 0.6 / Overpass `out body`): nodes, ways, multipolygon parts.
pub fn parse_osm(text: &str) -> Result<Osm, String> {
    let mut osm = Osm::default();
    let mut open = Open::None;
    let mut ntags: BTreeMap<String, String> = BTreeMap::new();
    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        let gt = rest.find('>').ok_or("unterminated tag")?;
        let tag = &rest[..gt];
        rest = &rest[gt + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let closing = tag.starts_with('/');
        let selfclose = tag.ends_with('/');
        let name_end = tag.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(tag.len());
        let name = if closing { tag[1..].trim() } else { &tag[..name_end] };
        let body = if closing { "" } else { &tag[name_end..] };
        let num = |a: &BTreeMap<&str, String>, k: &str| a.get(k).and_then(|v| v.parse::<i64>().ok());
        match (closing, name) {
            (false, "node") => {
                let a = attrs(body);
                let (Some(id), Some(lat), Some(lon)) = (
                    num(&a, "id"),
                    a.get("lat").and_then(|v| v.parse::<f64>().ok()),
                    a.get("lon").and_then(|v| v.parse::<f64>().ok()),
                ) else {
                    continue;
                };
                osm.nodes.insert(id, [lat, lon]);
                if !selfclose {
                    open = Open::Node(id);
                    ntags.clear();
                }
            }
            (false, "way") => {
                let a = attrs(body);
                let w = OsmWay { id: num(&a, "id").unwrap_or(0), ..Default::default() };
                if selfclose {
                    continue;
                }
                open = Open::Way(w);
            }
            (false, "relation") => {
                let a = attrs(body);
                if !selfclose {
                    open = Open::Rel(OsmRelation { id: num(&a, "id").unwrap_or(0), ..Default::default() });
                }
            }
            (false, "nd") => {
                if let Open::Way(w) = &mut open
                    && let Some(r) = num(&attrs(body), "ref")
                {
                    w.nodes.push(r);
                }
            }
            (false, "member") => {
                if let Open::Rel(r) = &mut open {
                    let a = attrs(body);
                    if a.get("type").is_some_and(|t| t == "way")
                        && let Some(id) = num(&a, "ref")
                    {
                        r.ways.push((id, a.get("role").cloned().unwrap_or_default()));
                    }
                }
            }
            (false, "tag") => {
                let a = attrs(body);
                let (Some(k), Some(v)) = (a.get("k"), a.get("v")) else { continue };
                match &mut open {
                    Open::Node(_) => {
                        ntags.insert(k.clone(), v.clone());
                    }
                    Open::Way(w) => {
                        w.tags.insert(k.clone(), v.clone());
                    }
                    Open::Rel(r) => {
                        r.tags.insert(k.clone(), v.clone());
                    }
                    Open::None => {}
                }
            }
            (true, "node") => {
                if let Open::Node(id) = std::mem::replace(&mut open, Open::None)
                    && !ntags.is_empty()
                {
                    osm.node_tags.push((id, std::mem::take(&mut ntags)));
                }
            }
            (true, "way") => {
                if let Open::Way(w) = std::mem::replace(&mut open, Open::None) {
                    osm.ways.push(w);
                }
            }
            (true, "relation") => {
                if let Open::Rel(r) = std::mem::replace(&mut open, Open::None) {
                    osm.relations.push(r);
                }
            }
            _ => {}
        }
    }
    Ok(osm)
}

// --- import -------------------------------------------------------------------------------

/// What an OSM area becomes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Area {
    Forest(ForestKind),
    Water,
    Cover(&'static str, u8),
}

fn tag<'a>(t: &'a BTreeMap<String, String>, k: &str) -> Option<&'a str> {
    t.get(k).map(String::as_str)
}

/// Area class of a closed way or multipolygon by its tags, with the land-cover painting order
/// (later layers paint over earlier ones).
fn area_kind(t: &BTreeMap<String, String>) -> Option<Area> {
    let lu = tag(t, "landuse");
    let nat = tag(t, "natural");
    if lu == Some("forest") || nat == Some("wood") {
        let kind =
            if tag(t, "leaf_type") == Some("needleleaved") { ForestKind::Coniferous } else { ForestKind::Deciduous };
        return Some(Area::Forest(kind));
    }
    if nat == Some("water") && !matches!(tag(t, "water"), Some("river" | "stream" | "canal" | "ditch")) {
        return Some(Area::Water);
    }
    if matches!(lu, Some("reservoir" | "basin")) {
        return Some(Area::Water);
    }
    Some(match (lu, nat) {
        (Some("farmland" | "orchard" | "vineyard" | "allotments"), _) => Area::Cover("cropland", 1),
        (Some("meadow" | "grass" | "village_green" | "recreation_ground"), _) | (_, Some("grassland")) => {
            Area::Cover("grassland", 1)
        }
        (Some("residential" | "farmyard" | "cemetery"), _) => Area::Cover("village", 2),
        (Some("industrial" | "commercial" | "retail" | "railway"), _) => Area::Cover("town", 2),
        (Some("logging"), _) | (_, Some("scrub" | "heath")) => Area::Cover("scrub", 3),
        (_, Some("wetland")) => Area::Cover("marsh", 4),
        _ => return None,
    })
}

fn road_class(t: &BTreeMap<String, String>) -> Option<(RoadClass, f32)> {
    if tag(t, "tunnel").is_some_and(|v| v != "no") || tag(t, "area") == Some("yes") {
        return None;
    }
    Some(match tag(t, "highway")? {
        "motorway" | "trunk" | "primary" | "motorway_link" | "trunk_link" | "primary_link" => (RoadClass::Main, 7.5),
        "secondary" | "tertiary" | "secondary_link" | "tertiary_link" | "unclassified" => (RoadClass::Secondary, 5.5),
        "residential" | "living_street" => (RoadClass::Street, 5.5),
        "track" => (RoadClass::Track, 3.5),
        _ => return None,
    })
}

/// River width and depth (m) by waterway type, unless the way has a `width`. Depths are
/// estimates for mean water (the TODO H5 season tables scale them).
fn river_size(t: &BTreeMap<String, String>) -> Option<(f32, f32)> {
    if tag(t, "tunnel").is_some_and(|v| v != "no") {
        return None;
    }
    let (w, d) = match tag(t, "waterway")? {
        "river" => (12.0, 1.5),
        "canal" => (10.0, 2.0),
        "stream" => (2.5, 0.4),
        _ => return None,
    };
    let w = tag(t, "width").and_then(leading_f32).unwrap_or(w);
    Some((w, d))
}

fn leading_f32(s: &str) -> Option<f32> {
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    s[..end].parse().ok()
}

/// Building class and height (m) from `building`, `height`, `building:levels`. Heights default
/// to typical German rural buildings (estimates): houses 8 m, sheds and garages 3 m.
fn building(t: &BTreeMap<String, String>) -> Option<BuildingProps> {
    let b = tag(t, "building")?;
    if b == "no" {
        return None;
    }
    let levels = tag(t, "building:levels").and_then(leading_f32);
    let (class, default_h) = match b {
        "garage" | "garages" | "shed" | "hut" | "cabin" | "carport" | "roof" => (BuildingClass::Wood, 3.0),
        "barn" | "stable" | "farm_auxiliary" | "greenhouse" => (BuildingClass::Wood, 6.0),
        "industrial" | "warehouse" | "factory" | "manufacture" => (BuildingClass::Industrial, 9.0),
        "apartments" | "commercial" | "office" | "retail" | "school" | "hospital" | "public" => {
            if levels.unwrap_or(0.0) >= 4.0 { (BuildingClass::Concrete, 14.0) } else { (BuildingClass::Masonry, 10.0) }
        }
        "church" | "chapel" => (BuildingClass::Masonry, 15.0),
        _ => (BuildingClass::Masonry, 8.0),
    };
    let h = tag(t, "height").and_then(leading_f32).or(levels.map(|l| l * 3.0 + 2.0)).unwrap_or(default_h);
    Some(BuildingProps { height_m: h.clamp(2.5, 80.0), class })
}

/// Join member ways into closed rings (outer role or none).
fn rings(ways: &[&[i64]]) -> Vec<Vec<i64>> {
    let mut left: Vec<Vec<i64>> = ways.iter().filter(|w| w.len() >= 2).map(|w| w.to_vec()).collect();
    let mut out = Vec::new();
    while let Some(mut ring) = left.pop() {
        loop {
            if ring.first() == ring.last() && ring.len() > 3 {
                out.push(ring);
                break;
            }
            let end = *ring.last().unwrap();
            let Some(k) = left.iter().position(|w| w[0] == end || *w.last().unwrap() == end) else { break };
            let mut w = left.swap_remove(k);
            if w[0] != end {
                w.reverse();
            }
            ring.extend_from_slice(&w[1..]);
        }
    }
    out
}

/// Run the import. Returns the package and a short report (counts, warnings).
pub fn import(spec: &ImportSpec, td: &TerrainData) -> Result<(AuthoringPackage, Vec<String>), String> {
    let [e0, n0, e1, n1] = spec.bbox;
    let cell = spec.cell_m;
    if !(e1 > e0 && n1 > n0 && cell > 0.0) {
        return Err("empty bbox".into());
    }
    let w = libm::round((e1 - e0) / cell) as usize;
    let h = libm::round((n1 - n0) / cell) as usize;
    let mut report = Vec::new();

    // Elevation: mean of the DEM pixels in each cell (bilinear where pixels are coarser).
    let (sum, cnt) = dem_cells(&spec.dem, spec, w, h)?;
    let mut z: Vec<f32> =
        sum.iter().zip(&cnt).map(|(&s, &c)| if c > 0 { (s / c as f64) as f32 } else { f32::NAN }).collect();
    let holes = z.iter().filter(|v| v.is_nan()).count();
    if holes * 2 > w * h {
        return Err(format!("the DEM covers {:.0} % of the bbox", 100.0 * (1.0 - holes as f64 / (w * h) as f64)));
    }
    if holes > 0 {
        report.push(format!("warning: {holes} cells without DEM data, filled from neighbours"));
        fill_holes(&mut z, w, h);
    }
    let hf = Heightfield::new(Grid::from_vec(w, h, z), cell);

    let manifest = MapManifest {
        id: spec.id.clone(),
        name: spec.name.clone(),
        width_cells: w,
        height_cells: h,
        cell_size_m: cell,
        seed: 0,
        recipe: None,
    };
    let mut pkg = AuthoringPackage::new_flat(manifest, 0.0);
    let grass = td.landcover_id("grassland").ok_or("land-cover class 'grassland' missing")?;
    let mut landcover = Grid::new(w, h, grass);
    // Land-cover raster under the OSM areas.
    if !spec.landcover.is_empty() {
        let mut ids = [None; 256];
        for (code, name) in &spec.class_map {
            ids[*code as usize] =
                Some(td.landcover_id(name).ok_or_else(|| format!("unknown land-cover class {name}"))?);
        }
        let tiles = load_tiles(&spec.landcover)?;
        let v = sample_cells(&tiles, spec, w, h, false);
        let (mut set, mut unmapped) = (0usize, 0usize);
        for (k, x) in v.iter().enumerate() {
            if !x.is_finite() {
                continue;
            }
            match ids[x.clamp(0.0, 255.0) as usize] {
                Some(id) => {
                    landcover.data[k] = id;
                    set += 1;
                }
                None => unmapped += 1,
            }
        }
        report.push(format!(
            "land cover: {:.0} % of cells from the raster, {unmapped} cells of unmapped classes",
            100.0 * set as f64 / (w * h) as f64
        ));
    }
    let mut elevation = hf.z.clone();

    if let Some(osm_path) = &spec.osm {
        let text = std::fs::read_to_string(osm_path).map_err(|e| format!("{}: {e}", osm_path.display()))?;
        let osm = parse_osm(&text)?;
        let local = |id: &i64| -> Option<Vec2> {
            let ll = osm.nodes.get(id)?;
            let p = utm_forward(ll[0], ll[1], spec.zone);
            Some([p[0] - e0, p[1] - n0])
        };
        let (wm, hm) = (w as f64 * cell, h as f64 * cell);
        let margin = 200.0;
        let inside = |p: &Vec2| p[0] >= 0.0 && p[1] >= 0.0 && p[0] <= wm && p[1] <= hm;
        let near = |p: &Vec2| p[0] >= -margin && p[1] >= -margin && p[0] <= wm + margin && p[1] <= hm + margin;
        // Runs of a polyline within the map plus a margin (cut where it leaves).
        let runs = |pts: Vec<Vec2>| -> Vec<Vec<Vec2>> {
            let mut out: Vec<Vec<Vec2>> = Vec::new();
            let mut cur: Vec<Vec2> = Vec::new();
            for p in pts {
                if near(&p) {
                    cur.push(p);
                } else if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            out.push(cur);
            out.into_iter()
                .filter(|r| {
                    r.len() >= 2 && (r.iter().any(inside) || r.windows(2).any(|s| crosses_box(s[0], s[1], wm, hm)))
                })
                .collect()
        };
        let way_pts = |wy: &OsmWay| -> Vec<Vec2> { wy.nodes.iter().filter_map(local).collect() };
        let ways_by_id: BTreeMap<i64, &OsmWay> = osm.ways.iter().map(|w| (w.id, w)).collect();

        let mut f = terrain::Features::default();
        let mut next = 1u32;
        let mut id = || {
            let v = next;
            next += 1;
            v
        };
        // Areas: closed ways and multipolygon outer rings.
        let mut areas: Vec<(Area, Vec<Vec2>)> = Vec::new();
        for wy in &osm.ways {
            if wy.nodes.len() >= 4
                && wy.nodes.first() == wy.nodes.last()
                && let Some(a) = area_kind(&wy.tags)
            {
                areas.push((a, way_pts(wy)));
            }
        }
        for r in &osm.relations {
            if tag(&r.tags, "type") != Some("multipolygon") {
                continue;
            }
            let Some(a) = area_kind(&r.tags) else { continue };
            let outer: Vec<&[i64]> = r
                .ways
                .iter()
                .filter(|(_, role)| role == "outer" || role.is_empty())
                .filter_map(|(wid, _)| ways_by_id.get(wid).map(|w| w.nodes.as_slice()))
                .collect();
            for ring in rings(&outer) {
                areas.push((a, ring.iter().filter_map(local).collect()));
            }
        }
        let mut lake_rings = Vec::new();
        for (a, mut ring) in areas {
            if ring.len() < 4 || (!ring.iter().any(inside) && !ring_covers_map(&ring, wm, hm)) {
                continue;
            }
            if ring.first() == ring.last() {
                ring.pop();
            }
            // Areas end at the map edge (a forest can reach kilometres beyond it).
            ring = clip_ring(&ring, wm, hm);
            if ring.len() < 3 {
                continue;
            }
            match a {
                Area::Forest(kind) => f.forests.push(Forest {
                    id: id(),
                    ring,
                    props: ForestProps { kind, height_m: DEFAULT_FOREST_HEIGHT_M },
                }),
                Area::Water => lake_rings.push(ring),
                Area::Cover(..) => {}
            }
        }
        // Land cover by painting order.
        for layer in 1..=4u8 {
            for wy in &osm.ways {
                if wy.nodes.first() != wy.nodes.last() {
                    continue;
                }
                if let Some(Area::Cover(name, l)) = area_kind(&wy.tags)
                    && l == layer
                    && let Some(c) = td.landcover_id(name)
                {
                    raster::fill_polygon(&way_pts(wy), cell, w, h, |i, j| landcover.set(i, j, c));
                }
            }
        }
        // Tree rows and hedges as hedgerow cells.
        if let Some(hedge) = td.landcover_id("hedgerow") {
            for wy in &osm.ways {
                if matches!(tag(&wy.tags, "natural"), Some("tree_row" | "hedge"))
                    || tag(&wy.tags, "barrier") == Some("hedge")
                {
                    for run in runs(way_pts(wy)) {
                        raster::near_polyline(&run, cell * 0.6, cell, w, h, |i, j, _, _| landcover.set(i, j, hedge));
                    }
                }
            }
        }
        // Lakes: level at the lowest shore point; the bed 2 m below it (0.5 m in the cells on
        // the shore), an estimate: the lidar DTM shows the water surface, not the bed.
        for ring in lake_rings {
            let level = ring.iter().filter(|p| inside(p)).map(|p| hf.height(p[0], p[1])).fold(f64::INFINITY, f64::min);
            if !level.is_finite() {
                continue;
            }
            let mut cells = Vec::new();
            raster::fill_polygon(&ring, cell, w, h, |i, j| cells.push(j * w + i));
            let set: std::collections::BTreeSet<usize> = cells.iter().copied().collect();
            for &k in &cells {
                let (i, j) = (k % w, k / w);
                let shore = [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)]
                    .iter()
                    .any(|&(a, b)| a >= w || b >= h || !set.contains(&(b * w + a)));
                let bed = level - if shore { 0.5 } else { 2.0 };
                elevation.data[k] = elevation.data[k].min(bed as f32);
            }
            let level_m = (libm::round(level * 100.0) / 100.0) as f32;
            f.lakes.push(Lake { id: id(), ring, props: LakeProps { level_m } });
        }
        for wy in &osm.ways {
            if let Some((class, width)) = road_class(&wy.tags) {
                for run in runs(way_pts(wy)) {
                    f.roads.push(Road { id: id(), points: run, props: RoadProps { class, width_m: width } });
                }
            } else if let Some((width, depth)) = river_size(&wy.tags) {
                for run in runs(way_pts(wy)) {
                    let n = run.len();
                    f.rivers.push(River {
                        id: id(),
                        points: run,
                        props: RiverProps { width_m: vec![width; n], depth_m: vec![depth; n] },
                    });
                }
            } else if tag(&wy.tags, "railway") == Some("rail") && tag(&wy.tags, "tunnel").is_none_or(|v| v == "no") {
                let tracks = tag(&wy.tags, "tracks").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1);
                for run in runs(way_pts(wy)) {
                    f.railways.push(Railway { id: id(), points: run, props: RailProps { tracks: tracks.clamp(1, 2) } });
                }
            } else if let Some(kind @ ("line" | "minor_line")) = tag(&wy.tags, "power") {
                // Overhead lines (AS7): OSM gives no wire height; transmission pylons some 30 m
                // with wires sagging to about 20 m, distribution poles about 10 m (estimate).
                let (wire, pylon) = if kind == "line" { (20.0, 30.0) } else { (7.0, 10.0) };
                for run in runs(way_pts(wy)) {
                    f.power_lines.push(PowerLine {
                        id: id(),
                        points: run,
                        props: PowerLineProps { wire_height_m: wire, pylon_height_m: pylon },
                    });
                }
            } else if wy.nodes.first() == wy.nodes.last()
                && wy.nodes.len() >= 4
                && let Some(props) = building(&wy.tags)
            {
                let mut ring = way_pts(wy);
                ring.pop();
                if ring.iter().all(inside) {
                    f.buildings.push(Building { id: id(), ring, props });
                }
            }
        }
        for (nid, t) in &osm.node_tags {
            if tag(t, "ford").is_some_and(|v| v != "no")
                && let Some(p) = local(nid)
                && inside(&p)
            {
                f.fords.push(Ford { id: id(), at: p, props: FordProps { depth_m: 0.5, bottom: FordBottom::Gravel } });
            }
        }
        report.push(format!(
            "osm: {} roads, {} rivers, {} lakes, {} forests, {} buildings, {} railways, {} power lines, {} fords",
            f.roads.len(),
            f.rivers.len(),
            f.lakes.len(),
            f.forests.len(),
            f.buildings.len(),
            f.railways.len(),
            f.power_lines.len(),
            f.fords.len()
        ));
        pkg.features = f;
    }

    // Canopy height: stands get the median of their cells, vegetated cells their own height.
    let canopy_m = if !spec.canopy.is_empty() {
        Some(sample_cells(&load_tiles(&spec.canopy)?, spec, w, h, true))
    } else if !spec.dsm.is_empty() {
        let (s, c) = dem_cells(&spec.dsm, spec, w, h)?;
        Some(
            s.iter()
                .zip(&c)
                .zip(&hf.z.data)
                .map(|((&s, &c), &z)| if c > 0 { (s / c as f64) as f32 - z } else { f32::NAN })
                .collect(),
        )
    } else {
        None
    };
    if let Some(cm) = canopy_m {
        let mut veg = vec![false; w * h];
        for (k, &id) in landcover.data.iter().enumerate() {
            let c = td.landcover(id);
            veg[k] = c.is_forest || c.name == "scrub" || c.name == "hedgerow";
        }
        for fo in pkg.features.forests.iter_mut() {
            let mut hs: Vec<f32> = Vec::new();
            raster::fill_polygon(&fo.ring, cell, w, h, |i, j| {
                veg[j * w + i] = true;
                let v = cm[j * w + i];
                if v.is_finite() && v >= MIN_CANOPY_M {
                    hs.push(v);
                }
            });
            if !hs.is_empty() {
                hs.sort_by(f32::total_cmp);
                fo.props.height_m = (hs[hs.len() / 2] * 2.0).round() / 2.0;
            }
        }
        let mut g = Grid::new(w, h, 0u8);
        let mut n = 0usize;
        for k in 0..w * h {
            if veg[k] && cm[k].is_finite() && cm[k] >= MIN_CANOPY_M {
                g.data[k] = terrain::bake::canopy_steps(cm[k] as f64).max(1);
                n += 1;
            }
        }
        report.push(format!("canopy: {n} vegetated cells with a measured height"));
        pkg.canopy_height = Some(g);
    }

    // Soil and moisture from the terrain (stage 5 rules; land cover from OSM is kept).
    let flow = crate::hydro::Flow::compute(&hf);
    let params = crate::recipe::CoverParams {
        forest_fraction: 0.0,
        forest_wavelength_m: 1000.0,
        marsh_moisture: 255,
        field_size_m: 200.0,
        hedgerow_share: 0.0,
    };
    let c = crate::cover::generate(&hf, &flow, &pkg.features.rivers, &params, td, crate::stage_seed(0, 5));
    pkg.elevation_base = elevation;
    pkg.landcover = landcover;
    pkg.soil = c.soil;
    pkg.moisture = c.moisture;
    report.push(format!("map {w}×{h} cells of {cell} m, elevation {:.1}–{:.1} m", min(&hf.z.data), max(&hf.z.data)));
    Ok((pkg, report))
}

/// Forest stand height when no canopy source is given (m; estimate for mature central European
/// stands, as the generator's default).
const DEFAULT_FOREST_HEIGHT_M: f32 = 20.0;
/// Canopy heights below this are ground (m): crops, grass and the noise of DSM − DTM.
const MIN_CANOPY_M: f32 = 2.0;

/// One georeferenced source tile.
struct Tile {
    g: Grid<f32>,
    geo: geotiff::GeoRef,
    nodata: Option<f32>,
    geographic: bool,
}

impl Tile {
    fn valid(&self, v: f32) -> bool {
        v.is_finite() && self.nodata.is_none_or(|nd| (v - nd).abs() >= 1e-3)
    }

    /// Value at a point in the tile's model space (projected metres, or lon/lat degrees):
    /// the nearest pixel, or bilinear between pixel centres (no-data corners dropped).
    fn at(&self, x: f64, y: f64, bilinear: bool) -> Option<f32> {
        let fx = (x - self.geo.west) / self.geo.pixel_x;
        let fy = (self.geo.north - y) / self.geo.pixel_y; // rows from the top
        let (w, h) = (self.g.w as f64, self.g.h as f64);
        if !(fx >= 0.0 && fy >= 0.0 && fx < w && fy < h) {
            return None;
        }
        let px = |i: usize, r: usize| self.g.data[(self.g.h - 1 - r) * self.g.w + i];
        if !bilinear {
            let v = px(fx as usize, fy as usize);
            return self.valid(v).then_some(v);
        }
        let (cx, cy) = ((fx - 0.5).clamp(0.0, w - 1.0), (fy - 0.5).clamp(0.0, h - 1.0));
        let (i0, r0) = (cx as usize, cy as usize);
        let (i1, r1) = ((i0 + 1).min(self.g.w - 1), (r0 + 1).min(self.g.h - 1));
        let (tx, ty) = (cx - i0 as f64, cy - r0 as f64);
        let (mut s, mut ws) = (0.0f64, 0.0f64);
        for (i, r, wt) in
            [(i0, r0, (1.0 - tx) * (1.0 - ty)), (i1, r0, tx * (1.0 - ty)), (i0, r1, (1.0 - tx) * ty), (i1, r1, tx * ty)]
        {
            let v = px(i, r);
            if self.valid(v) && wt > 0.0 {
                s += v as f64 * wt;
                ws += wt;
            }
        }
        (ws > 1e-9).then(|| (s / ws) as f32)
    }
}

fn load_tiles(paths: &[PathBuf]) -> Result<Vec<Tile>, String> {
    paths
        .iter()
        .map(|p| {
            let (g, geo, nodata, geographic) = geotiff::read_any_georef(p).map_err(|e| e.to_string())?;
            Ok(Tile { g, geo, nodata, geographic })
        })
        .collect()
}

/// Every map cell centre in UTM (E, N) and, if any tile is geographic, in (lon, lat): exact on
/// a 16-cell lattice and bilinear between (the projection is smooth to millimetres there).
fn cell_positions(spec: &ImportSpec, w: usize, h: usize, geographic: bool) -> (Vec<Vec2>, Vec<Vec2>) {
    let [e0, n0, ..] = spec.bbox;
    let c = spec.cell_m;
    let utm: Vec<Vec2> =
        (0..w * h).map(|k| [e0 + ((k % w) as f64 + 0.5) * c, n0 + ((k / w) as f64 + 0.5) * c]).collect();
    if !geographic {
        return (utm, Vec::new());
    }
    const STEP: usize = 16;
    let (lw, lh) = (w.div_ceil(STEP) + 1, h.div_ceil(STEP) + 1);
    let lattice: Vec<Vec2> = (0..lw * lh)
        .map(|k| {
            let (a, b) = ((k % lw) * STEP, (k / lw) * STEP);
            let ll = utm_inverse(e0 + (a as f64 + 0.5) * c, n0 + (b as f64 + 0.5) * c, spec.zone);
            [ll[1], ll[0]]
        })
        .collect();
    let ll = (0..w * h)
        .map(|k| {
            let (i, j) = (k % w, k / w);
            let (a, b) = (i / STEP, j / STEP);
            let (tx, ty) = ((i % STEP) as f64 / STEP as f64, (j % STEP) as f64 / STEP as f64);
            let q = |a: usize, b: usize| lattice[b * lw + a];
            let (p00, p10, p01, p11) = (q(a, b), q(a + 1, b), q(a, b + 1), q(a + 1, b + 1));
            let f =
                |d: usize| (p00[d] * (1.0 - tx) + p10[d] * tx) * (1.0 - ty) + (p01[d] * (1.0 - tx) + p11[d] * tx) * ty;
            [f(0), f(1)]
        })
        .collect();
    (utm, ll)
}

/// The tiles' value at each map cell centre, NaN where no tile has data (the first tile that
/// does wins).
fn sample_cells(tiles: &[Tile], spec: &ImportSpec, w: usize, h: usize, bilinear: bool) -> Vec<f32> {
    let (utm, ll) = cell_positions(spec, w, h, tiles.iter().any(|t| t.geographic));
    (0..w * h)
        .map(|k| {
            tiles
                .iter()
                .find_map(|t| {
                    let p = if t.geographic { ll[k] } else { utm[k] };
                    t.at(p[0], p[1], bilinear)
                })
                .unwrap_or(f32::NAN)
        })
        .collect()
}

/// Sum and count of elevation samples per cell: the mean of the pixels in a cell for tiles at
/// least as fine as the cells, one bilinear sample at the cell centre for coarser tiles.
fn dem_cells(paths: &[PathBuf], spec: &ImportSpec, w: usize, h: usize) -> Result<(Vec<f64>, Vec<u32>), String> {
    let [e0, n0, e1, n1] = spec.bbox;
    let cell = spec.cell_m;
    let mut sum = vec![0.0f64; w * h];
    let mut cnt = vec![0u32; w * h];
    for path in paths {
        let (g, geo, nodata) = geotiff::read_f32_georef(path).map_err(|e| e.to_string())?;
        if geo.pixel_x > cell * 1.01 || geo.pixel_y > cell * 1.01 {
            let t = Tile { g, geo, nodata, geographic: false };
            for k in 0..w * h {
                let (e, n) = (e0 + ((k % w) as f64 + 0.5) * cell, n0 + ((k / w) as f64 + 0.5) * cell);
                if let Some(v) = t.at(e, n, true) {
                    sum[k] += v as f64;
                    cnt[k] += 1;
                }
            }
            continue;
        }
        for pj in 0..g.h {
            let n = geo.north - (g.h - pj) as f64 * geo.pixel_y + geo.pixel_y / 2.0;
            if n < n0 || n >= n1 {
                continue;
            }
            let j = ((n - n0) / cell) as usize;
            for pi in 0..g.w {
                let e = geo.west + (pi as f64 + 0.5) * geo.pixel_x;
                if e < e0 || e >= e1 {
                    continue;
                }
                let v = g.data[pj * g.w + pi];
                if !v.is_finite() || nodata.is_some_and(|nd| (v - nd).abs() < 1e-3) {
                    continue;
                }
                let i = ((e - e0) / cell) as usize;
                if i < w && j < h {
                    sum[j * w + i] += v as f64;
                    cnt[j * w + i] += 1;
                }
            }
        }
    }
    Ok((sum, cnt))
}

fn min(v: &[f32]) -> f32 {
    v.iter().copied().fold(f32::INFINITY, f32::min)
}

fn max(v: &[f32]) -> f32 {
    v.iter().copied().fold(f32::NEG_INFINITY, f32::max)
}

/// Clip a ring to the box [0, wm] × [0, hm] (Sutherland–Hodgman, one edge at a time).
fn clip_ring(ring: &[Vec2], wm: f64, hm: f64) -> Vec<Vec2> {
    let mut out = ring.to_vec();
    // (axis, limit, keep below the limit)
    for (ax, lim, below) in [(0usize, 0.0, false), (0, wm, true), (1, 0.0, false), (1, hm, true)] {
        let inside = |p: &Vec2| if below { p[ax] <= lim } else { p[ax] >= lim };
        let input = std::mem::take(&mut out);
        let n = input.len();
        for k in 0..n {
            let (a, b) = (input[(k + n - 1) % n], input[k]);
            let cut = |a: Vec2, b: Vec2| {
                let t = (lim - a[ax]) / (b[ax] - a[ax]);
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            };
            match (inside(&a), inside(&b)) {
                (true, true) => out.push(b),
                (true, false) => out.push(cut(a, b)),
                (false, true) => {
                    out.push(cut(a, b));
                    out.push(b);
                }
                (false, false) => {}
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

/// Does the segment a–b pass through the box [0, wm] × [0, hm] (Liang–Barsky clipping)?
fn crosses_box(a: Vec2, b: Vec2, wm: f64, hm: f64) -> bool {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a[0]), (dx, wm - a[0]), (-dy, a[1]), (dy, hm - a[1])] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    t0 <= t1
}

/// A ring with no vertex in the map can still cover it (a forest round the whole box).
fn ring_covers_map(ring: &[Vec2], wm: f64, hm: f64) -> bool {
    let c = [wm / 2.0, hm / 2.0];
    let mut inside = false;
    let n = ring.len();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        if (a[1] > c[1]) != (b[1] > c[1]) && c[0] < (b[0] - a[0]) * (c[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

/// Fill NaN cells from their neighbours (repeated 4-neighbour means), then any rest with the
/// mean of the known cells.
fn fill_holes(z: &mut [f32], w: usize, h: usize) {
    for _ in 0..64 {
        let src = z.to_vec();
        let mut left = 0;
        for j in 0..h {
            for i in 0..w {
                let k = j * w + i;
                if !src[k].is_nan() {
                    continue;
                }
                let (mut s, mut n) = (0.0, 0);
                for (a, b) in [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)] {
                    if a < w && b < h && !src[b * w + a].is_nan() {
                        s += src[b * w + a];
                        n += 1;
                    }
                }
                if n > 0 {
                    z[k] = s / n as f32;
                } else {
                    left += 1;
                }
            }
        }
        if left == 0 {
            return;
        }
    }
    let known: Vec<f32> = z.iter().copied().filter(|v| !v.is_nan()).collect();
    let mean = known.iter().sum::<f32>() / known.len().max(1) as f32;
    z.iter_mut().filter(|v| v.is_nan()).for_each(|v| *v = mean);
}

/// The sidecar `import.toml` next to `map.toml`: where the map is on Earth and what it was made
/// from (licences: OSM data is ODbL, attribution "© OpenStreetMap contributors").
pub fn write_sidecar(dir: &Path, spec: &ImportSpec) -> std::io::Result<()> {
    let [e0, n0, e1, n1] = spec.bbox;
    let sw = utm_inverse(e0, n0, spec.zone);
    let ne = utm_inverse(e1, n1, spec.zone);
    let dem: Vec<String> =
        spec.dem.iter().map(|p| format!("\"{}\"", p.file_name().unwrap_or_default().to_string_lossy())).collect();
    let mut s = format!(
        "# Real-world import (TODO H1). The map frame is x = E - east_m, y = N - north_m.\ncrs = \"UTM zone {}N (ETRS89/WGS84)\"\neast_m = {e0}\nnorth_m = {n0}\nbbox_utm = [{e0}, {n0}, {e1}, {n1}]\nbbox_wgs84 = [{:.6}, {:.6}, {:.6}, {:.6}] # lat/lon SW, NE\ndem = [{}]\n",
        spec.zone,
        sw[0],
        sw[1],
        ne[0],
        ne[1],
        dem.join(", ")
    );
    for (key, paths) in [("landcover", &spec.landcover), ("canopy", &spec.canopy), ("dsm", &spec.dsm)] {
        if !paths.is_empty() {
            let names: Vec<String> =
                paths.iter().map(|p| format!("\"{}\"", p.file_name().unwrap_or_default().to_string_lossy())).collect();
            s += &format!("{key} = [{}]\n", names.join(", "));
        }
    }
    if let Some(o) = &spec.osm {
        s += &format!(
            "osm = \"{}\"\nosm_licence = \"ODbL 1.0; (c) OpenStreetMap contributors\"\n",
            o.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    std::fs::write(dir.join("import.toml"), s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Meridian distance for GRS80 at 45° and 50° (k0 · M): 4 984 944.38 m and 5 540 847.04 m
    /// (standard tables, e.g. NGA TM8358.2), so northings 4 982 950.40 m and 5 538 630.70 m.
    #[test]
    fn utm_on_the_central_meridian_matches_the_meridian_arc() {
        let p = utm_forward(45.0, 9.0, 32);
        assert!((p[0] - 500_000.0).abs() < 1e-6 && (p[1] - 4_982_950.40).abs() < 0.05, "{p:?}");
        let p = utm_forward(50.0, 9.0, 32);
        assert!((p[1] - 5_538_630.70).abs() < 0.05, "{p:?}");
    }

    #[test]
    fn utm_is_symmetric_about_the_central_meridian_and_inverts() {
        let a = utm_forward(50.66, 6.4, 32);
        let b = utm_forward(50.66, 11.6, 32);
        assert!((a[0] - 500_000.0 + (b[0] - 500_000.0)).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
        // 2.6° west of the meridian at 50.66° N: about 184 km (cos φ · 111.3 km/° · 2.6, plus
        // the scale factor).
        assert!((a[0] - 316_241.25).abs() < 1.0, "{a:?}");
        let ll = utm_inverse(a[0], a[1], 32);
        assert!((ll[0] - 50.66).abs() < 1e-9 && (ll[1] - 6.4).abs() < 1e-9, "{ll:?}");
    }

    #[test]
    fn osm_reader_reads_nodes_ways_tags_and_relations() {
        let t = r#"<?xml version="1.0"?><osm><node id="1" lat="50.1" lon="6.2"/><node id="2" lat="50.2" lon="6.3"><tag k="ford" v="yes"/></node>
            <way id="10"><nd ref="1"/><nd ref="2"/><tag k="highway" v="track"/><tag k="name" v="A &amp; B"/></way>
            <relation id="20"><member type="way" ref="10" role="outer"/><tag k="type" v="multipolygon"/></relation></osm>"#;
        let o = parse_osm(t).unwrap();
        assert_eq!(o.nodes.len(), 2);
        assert_eq!(o.node_tags.len(), 1);
        assert_eq!(o.ways[0].nodes, vec![1, 2]);
        assert_eq!(o.ways[0].tags["name"], "A & B");
        assert_eq!(o.relations[0].ways, vec![(10, "outer".to_string())]);
    }

    #[test]
    fn rings_clip_to_the_map() {
        let r = clip_ring(&[[-100.0, -100.0], [50.0, -100.0], [50.0, 50.0], [-100.0, 50.0]], 1000.0, 1000.0);
        assert_eq!(r.len(), 4);
        assert!(r.iter().all(|p| p[0] >= 0.0 && p[1] >= 0.0 && p[0] <= 50.0 && p[1] <= 50.0), "{r:?}");
        assert!(clip_ring(&[[-10.0, -10.0], [-5.0, -10.0], [-5.0, -5.0]], 100.0, 100.0).is_empty());
    }

    #[test]
    fn rings_join_member_ways() {
        let r = rings(&[&[1, 2, 3], &[5, 1], &[3, 4, 5]]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].first(), r[0].last());
        assert_eq!(r[0].len(), 6);
    }
}
