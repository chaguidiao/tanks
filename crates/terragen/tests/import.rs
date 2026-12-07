//! Real-world import end to end (TERRAIN.md §7, TODO H1) on a small synthetic fixture in
//! `tests/fixtures/import/` (no downloaded data is committed): a 30 m DEM with a no-data patch,
//! an OpenStreetMap extract, a WorldCover-coded land-cover raster in WGS 84 and a canopy-height
//! raster in UTM. The fixture stands in for one 4 km square in UTM zone 32 (E 312–316 km,
//! N 5615–5619 km); the terrain is invented. `write_import_fixture` (ignored) rewrites it.

use std::fmt::Write as _;
use std::path::PathBuf;

use sim_data::DataSet;
use terragen::import::{ImportSpec, ImportTables, import, utm_forward, utm_inverse};
use terrain::geotiff::{self, GeoRef};
use terrain::{Grid, bake};

const E0: f64 = 312_000.0;
const N0: f64 = 5_615_000.0;
const SIZE: f64 = 4000.0;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/import")
}

/// The fixture's import: what `tanks-headless import` builds from the same files.
fn spec() -> ImportSpec {
    let d = fixture_dir();
    let mut s = ImportSpec::new("import-fixture", [E0, N0, E0 + SIZE, N0 + SIZE], vec![d.join("dem.tif")]);
    s.osm = Some(d.join("area.osm"));
    s.landcover = vec![d.join("worldcover.tif")];
    s.class_map = ImportTables::load(&data_dir()).unwrap().worldcover;
    s.canopy = vec![d.join("canopy.tif")];
    s
}

// --- the invented terrain (map frame: x = E - E0, y = N - N0) -------------------------------

fn ground(x: f64, y: f64) -> f64 {
    let valley = -22.0 * (-((y - stream_y(x)) / 260.0).powi(2)).exp();
    320.0 + 0.012 * y + valley + 9.0 * (x / 650.0).sin() * (y / 900.0).cos()
}

fn stream_y(x: f64) -> f64 {
    1500.0 + 60.0 * (x / 500.0).sin()
}

fn in_rect(x: f64, y: f64, r: [f64; 4]) -> bool {
    x >= r[0] && y >= r[1] && x <= r[2] && y <= r[3]
}

const FOREST_SW: [f64; 4] = [300.0, 300.0, 1500.0, 1100.0];
const FOREST_NE: [f64; 4] = [3000.0, 3100.0, 3800.0, 3800.0];
/// Wooded in the land-cover raster only (no OSM forest there).
const WOOD_RASTER: [f64; 4] = [200.0, 2900.0, 1100.0, 3700.0];
const VILLAGE: [f64; 2] = [2000.0, 2200.0];
const LAKE: [f64; 3] = [3200.0, 800.0, 90.0];

#[test]
#[ignore = "rewrites the committed fixture"]
fn write_import_fixture() {
    let d = fixture_dir();
    std::fs::create_dir_all(&d).unwrap();
    // DEM: 30 m pixels (GLO-30-like) a little beyond the map, a 2 × 2 pixel no-data patch.
    let (px, n) = (30.0, 148usize);
    let (west, north) = (E0 - 210.0, N0 + SIZE + 210.0);
    let mut z = Grid::new(n, n, 0.0f32);
    for j in 0..n {
        for i in 0..n {
            let x = west + (i as f64 + 0.5) * px - E0;
            let y = north - (n - j) as f64 * px + px / 2.0 - N0;
            let hole = (60..62).contains(&i) && (100..102).contains(&j);
            z.set(i, j, if hole { -9999.0 } else { (ground(x, y) * 10.0).round() as f32 / 10.0 });
        }
    }
    geotiff::write_f32_georef(&d.join("dem.tif"), &z, GeoRef { west, north, pixel_x: px, pixel_y: px }, Some(-9999.0))
        .unwrap();

    // Land cover in WGS 84 (WorldCover codes), 0.0006° pixels over the map plus a margin.
    let (lon0, lat0, lon1, lat1, step) = (6.330, 50.650, 6.405, 50.700, 0.0006);
    let (lw, lh) = (((lon1 - lon0) / step) as usize, ((lat1 - lat0) / step) as usize);
    let mut lc = Grid::new(lw, lh, 40u8);
    for j in 0..lh {
        for i in 0..lw {
            let (lon, lat) = (lon0 + (i as f64 + 0.5) * step, lat0 + (j as f64 + 0.5) * step);
            let p = utm_forward(lat, lon, 32);
            let (x, y) = (p[0] - E0, p[1] - N0);
            let near_village = (x - VILLAGE[0]).hypot(y - VILLAGE[1]) < 250.0;
            let c = if in_rect(x, y, FOREST_SW) || in_rect(x, y, FOREST_NE) || in_rect(x, y, WOOD_RASTER) {
                10
            } else if near_village {
                50
            } else if (x - LAKE[0]).hypot(y - LAKE[1]) < LAKE[2] + 70.0 {
                90
            } else if (y - stream_y(x)).abs() < 150.0 {
                30
            } else {
                40
            };
            lc.set(i, j, c);
        }
    }
    let geo = GeoRef { west: lon0, north: lat0 + lh as f64 * step, pixel_x: step, pixel_y: step };
    geotiff::write_u8_georef(&d.join("worldcover.tif"), &lc, geo, true).unwrap();

    // Canopy height (m) in UTM, 20 m pixels; the village's roofs show too (a DSM-derived
    // product does), and the import must not read them as trees.
    let (cp, cn) = (20.0, 200usize);
    let mut ch = Grid::new(cn, cn, 0u8);
    for j in 0..cn {
        for i in 0..cn {
            let (x, y) = ((i as f64 + 0.5) * cp, (j as f64 + 0.5) * cp);
            let v = if in_rect(x, y, FOREST_SW) {
                24
            } else if in_rect(x, y, FOREST_NE) {
                28
            } else if in_rect(x, y, WOOD_RASTER) {
                16
            } else if (x - VILLAGE[0]).hypot(y - VILLAGE[1]) < 150.0 {
                8
            } else {
                0
            };
            ch.set(i, j, v);
        }
    }
    let geo = GeoRef { west: E0, north: N0 + SIZE, pixel_x: cp, pixel_y: cp };
    geotiff::write_u8_georef(&d.join("canopy.tif"), &ch, geo, false).unwrap();

    std::fs::write(d.join("area.osm"), osm_xml()).unwrap();
}

/// OSM XML writer for the fixture.
#[derive(Default)]
struct OsmOut {
    nodes: String,
    ways: String,
    next_node: i64,
    next_way: i64,
}

impl OsmOut {
    fn node(&mut self, x: f64, y: f64, tags: &[(&str, &str)]) -> i64 {
        let ll = utm_inverse(E0 + x, N0 + y, 32);
        self.next_node += 1;
        let id = self.next_node;
        if tags.is_empty() {
            let _ = writeln!(self.nodes, r#"  <node id="{id}" lat="{:.7}" lon="{:.7}"/>"#, ll[0], ll[1]);
        } else {
            let _ = writeln!(self.nodes, r#"  <node id="{id}" lat="{:.7}" lon="{:.7}">"#, ll[0], ll[1]);
            for (k, v) in tags {
                let _ = writeln!(self.nodes, r#"    <tag k="{k}" v="{v}"/>"#);
            }
            self.nodes.push_str("  </node>\n");
        }
        id
    }

    fn way(&mut self, refs: &[i64], tags: &[(&str, &str)]) -> i64 {
        self.next_way += 1;
        let id = 1000 + self.next_way;
        let _ = writeln!(self.ways, r#"  <way id="{id}">"#);
        for r in refs {
            let _ = writeln!(self.ways, r#"    <nd ref="{r}"/>"#);
        }
        for (k, v) in tags {
            let _ = writeln!(self.ways, r#"    <tag k="{k}" v="{v}"/>"#);
        }
        self.ways.push_str("  </way>\n");
        id
    }

    fn line(&mut self, pts: &[(f64, f64)], tags: &[(&str, &str)]) -> i64 {
        let refs: Vec<i64> = pts.iter().map(|&(x, y)| self.node(x, y, &[])).collect();
        self.way(&refs, tags)
    }

    fn area(&mut self, pts: &[(f64, f64)], tags: &[(&str, &str)]) -> i64 {
        let mut refs: Vec<i64> = pts.iter().map(|&(x, y)| self.node(x, y, &[])).collect();
        refs.push(refs[0]);
        self.way(&refs, tags)
    }
}

fn rect(r: [f64; 4]) -> Vec<(f64, f64)> {
    vec![(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])]
}

/// The OSM extract: roads through the village, a stream with a ford, a lake, two forests (one
/// a multipolygon), farmland, a hedge, a railway and the village's buildings.
fn osm_xml() -> String {
    let mut o = OsmOut::default();
    // Roads: a secondary road west to east through the village (leaving the map at both
    // ends), a tertiary road north to south over the stream, a street, a track to the ford.
    let mut pts: Vec<(f64, f64)> =
        (0..=22).map(|k| (-200.0 + k as f64 * 200.0, VILLAGE[1] + 40.0 * (k as f64 * 0.7).sin())).collect();
    pts[11].1 = VILLAGE[1];
    o.line(&pts, &[("highway", "secondary"), ("name", "Hauptstrasse")]);
    let pts: Vec<(f64, f64)> =
        (0..=20).map(|k| (VILLAGE[0] + 30.0 * (k as f64 * 0.5).sin(), -100.0 + k as f64 * 210.0)).collect();
    o.line(&pts, &[("highway", "tertiary")]);
    o.line(&[(2000.0, 2500.0), (2150.0, 2350.0), (2250.0, 2200.0)], &[("highway", "residential")]);
    let fx = 3000.0;
    let refs = vec![
        o.node(fx, 2240.0, &[]),
        o.node(fx + 40.0, 1900.0, &[]),
        o.node(fx, stream_y(fx), &[("ford", "yes")]),
        o.node(fx - 30.0, 1100.0, &[]),
        o.node(fx - 60.0, 600.0, &[]),
    ];
    o.way(&refs, &[("highway", "track"), ("tracktype", "grade2")]);
    // A tunnel is left out.
    o.line(&[(500.0, 3900.0), (900.0, 3950.0)], &[("highway", "secondary"), ("tunnel", "yes")]);

    // The stream, west to east, and a lake.
    let pts: Vec<(f64, f64)> = (0..=42)
        .map(|k| {
            let x = -100.0 + k as f64 * 100.0;
            (x, stream_y(x))
        })
        .collect();
    o.line(&pts, &[("waterway", "stream"), ("name", "Kallbach")]);
    let lake: Vec<(f64, f64)> = (0..16)
        .map(|k| {
            let a = k as f64 * std::f64::consts::TAU / 16.0;
            (LAKE[0] + LAKE[2] * a.cos(), LAKE[1] + LAKE[2] * 0.8 * a.sin())
        })
        .collect();
    o.area(&lake, &[("natural", "water")]);

    // Forests: a closed way (mixed, read as deciduous) and a multipolygon (needleleaved) whose
    // outer ring is two ways.
    o.area(&rect(FOREST_SW), &[("landuse", "forest"), ("leaf_type", "mixed")]);
    let r = rect(FOREST_NE);
    let c: Vec<i64> = r.iter().map(|&(x, y)| o.node(x, y, &[])).collect();
    let w1 = o.way(&[c[0], c[1], c[2]], &[]);
    let w2 = o.way(&[c[2], c[3], c[0]], &[]);
    let rel = format!(
        "  <relation id=\"5000\">\n    <member type=\"way\" ref=\"{w1}\" role=\"outer\"/>\n    <member type=\"way\" ref=\"{w2}\" role=\"outer\"/>\n    <tag k=\"type\" v=\"multipolygon\"/>\n    <tag k=\"natural\" v=\"wood\"/>\n    <tag k=\"leaf_type\" v=\"needleleaved\"/>\n  </relation>\n"
    );

    // Farmland north of the village, a meadow in the valley, the village's residential area.
    o.area(&rect([2400.0, 2600.0, 3800.0, 3000.0]), &[("landuse", "farmland")]);
    o.area(&rect([1600.0, 1250.0, 2600.0, 1700.0]), &[("landuse", "meadow")]);
    o.area(&rect([1750.0, 2000.0, 2300.0, 2420.0]), &[("landuse", "residential")]);
    o.line(&[(2400.0, 2600.0), (2400.0, 3000.0)], &[("barrier", "hedge")]);
    o.line(&[(-50.0, 3300.0), (4050.0, 3350.0)], &[("railway", "rail")]);

    // Buildings along the roads (houses, a church, barns); one with levels, one with a height.
    let at = [
        (1850.0, 2265.0),
        (1900.0, 2265.0),
        (1950.0, 2270.0),
        (2060.0, 2270.0),
        (2110.0, 2265.0),
        (2160.0, 2260.0),
        (1860.0, 2140.0),
        (1920.0, 2135.0),
        (2070.0, 2135.0),
        (2130.0, 2145.0),
        (2060.0, 2330.0),
        (1960.0, 2340.0),
        (1940.0, 2060.0),
        (2070.0, 2060.0),
    ];
    for (k, &(bx, by)) in at.iter().enumerate() {
        let kind = match k {
            0 => "church",
            3 | 9 => "barn",
            _ => "house",
        };
        let mut tags = vec![("building", kind)];
        if k == 1 {
            tags.push(("building:levels", "2"));
        }
        if k == 2 {
            tags.push(("height", "9.5"));
        }
        o.area(&[(bx - 10.0, by - 7.0), (bx + 10.0, by - 7.0), (bx + 10.0, by + 7.0), (bx - 10.0, by + 7.0)], &tags);
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Synthetic test fixture for tanks-headless import (invented features; not OpenStreetMap data). -->\n<osm version=\"0.6\" generator=\"tanks import fixture\">\n{}{}{rel}</osm>\n",
        o.nodes, o.ways
    )
}

// --- the checks ---------------------------------------------------------------------------

#[test]
fn the_fixture_imports_with_every_layer() {
    let ds = DataSet::load(&data_dir()).unwrap();
    let (pkg, report) = import(&spec(), &ds.terrain).unwrap();
    let text = report.join("\n");
    assert_eq!((pkg.manifest.width_cells, pkg.manifest.height_cells), (1000, 1000));
    // Elevation from the 30 m DEM, bilinear: within a decimetre or so of the invented ground
    // away from the no-data patch, which is filled from its neighbours.
    for (x, y) in [(1000.0, 1000.0), (2002.0, 2202.0), (3500.0, 3500.0), (100.0, 3900.0)] {
        let (i, j) = ((x / 4.0) as usize, (y / 4.0) as usize);
        let z = pkg.elevation_base.get(i, j) as f64;
        assert!((z - ground(i as f64 * 4.0 + 2.0, j as f64 * 4.0 + 2.0)).abs() < 1.0, "{x},{y}: {z}");
    }
    assert!(pkg.elevation_base.data.iter().all(|v| v.is_finite() && *v > 250.0 && *v < 450.0));
    assert!(text.contains("osm: 4 roads"), "{text}");
    let f = &pkg.features;
    assert_eq!(f.rivers.len(), 1);
    assert_eq!(f.lakes.len(), 1);
    assert_eq!(f.forests.len(), 2);
    assert_eq!(f.buildings.len(), 14);
    assert_eq!(f.fords.len(), 1);
    assert_eq!(f.railways.len(), 1);
    // Canopy: stands take the median measured height; roofs in the village are not trees.
    let mut heights: Vec<f32> = f.forests.iter().map(|f| f.props.height_m).collect();
    heights.sort_by(f32::total_cmp);
    assert_eq!(heights, vec![24.0, 28.0], "{text}");
    let canopy = pkg.canopy_height.as_ref().expect("canopy layer");
    let at = |x: f64, y: f64| canopy.get((x / 4.0) as usize, (y / 4.0) as usize);
    assert_eq!(at(VILLAGE[0], VILLAGE[1]), 0);
    assert_eq!(at(600.0, 3300.0), bake::canopy_steps(16.0), "raster-only wood");
    // Land cover: the raster where OSM paints nothing, OSM areas over it.
    let lc =
        |x: f64, y: f64| ds.terrain.landcover(pkg.landcover.get((x / 4.0) as usize, (y / 4.0) as usize)).name.clone();
    assert_eq!(lc(600.0, 3300.0), "deciduous_forest");
    assert_eq!(lc(3000.0, 2800.0), "cropland");
    assert_eq!(lc(2000.0, 1400.0), "grassland");
    assert_eq!(lc(LAKE[0] + 115.0, LAKE[1]), "marsh");
    // Bake: the stream carved, a bridge where the roads cross it, the forest stands' canopy.
    let classes = terrain::mobility::all_classes(&ds);
    let baked = bake(&pkg, &ds.terrain, &classes);
    assert!(!baked.bridges.is_empty(), "the roads bridge the stream");
    assert!(baked.water_depth.data.iter().any(|&d| d > 1.0), "the lake has a bed");
    assert_eq!(baked.canopy.get(1000 / 4, 600 / 4), bake::canopy_steps(24.0));
    let findings = terragen::validate::check(&pkg, &baked, None).findings;
    for check in ["road crossings of rivers have a bridge or ford", "settlements reachable from the map edge"] {
        assert!(findings.iter().any(|f| f.check.starts_with(check) && f.ok), "{check}: {findings:?}");
    }
    // Deterministic.
    let (again, _) = import(&spec(), &ds.terrain).unwrap();
    assert_eq!(pkg.input_hash(), again.input_hash());
}
