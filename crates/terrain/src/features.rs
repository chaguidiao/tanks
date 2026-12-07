//! Vector features of the authoring package, stored as GeoJSON FeatureCollections in local
//! metric coordinates (TERRAIN.md §2.2). Each feature has a stable numeric id.

use std::path::Path;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Result, TerrainError, Vec2};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Features {
    pub rivers: Vec<River>,
    pub roads: Vec<Road>,
    pub forests: Vec<Forest>,
    pub buildings: Vec<Building>,
    /// Authored bridges (M8d): a line along a road crossing water and its load class; the
    /// baker gives the crossing under it that class. Optional file.
    pub bridges: Vec<Bridge>,
    /// Fords (TODO D7): known crossing points of a river with their depth and bottom. Optional
    /// file.
    pub fords: Vec<Ford>,
    /// Lakes and ponds (TODO H2): a shore ring and a water level; the baker floods the ground
    /// below the level inside the ring. Optional file.
    pub lakes: Vec<Lake>,
    /// Railways (TODO H2): a centreline; the baker grades a corridor to a gentle profile
    /// (embankments and cuttings). Optional file.
    pub railways: Vec<Railway>,
    /// Overhead power lines (AIR AS7, TERRAIN.md §5.7): pylons and the lowest wire height. They
    /// do not block ground sight or movement; helicopters climb over them. Optional file.
    pub power_lines: Vec<PowerLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerLineProps {
    /// Lowest wire height above ground between pylons (m), sag included.
    pub wire_height_m: f32,
    /// Pylon height (m): display.
    pub pylon_height_m: f32,
}

/// A power line: a pylon at every point, wires between consecutive pylons.
#[derive(Debug, Clone, PartialEq)]
pub struct PowerLine {
    pub id: u32,
    pub points: Vec<Vec2>,
    pub props: PowerLineProps,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LakeProps {
    /// Water surface elevation (m).
    pub level_m: f32,
}

/// A lake (TERRAIN.md §5.2): impassable except where its edge is shallow enough to ford.
#[derive(Debug, Clone, PartialEq)]
pub struct Lake {
    pub id: u32,
    /// Shore ring (not repeated at the end).
    pub ring: Vec<Vec2>,
    pub props: LakeProps,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RailProps {
    /// Number of tracks (1 or 2): sets the formation width.
    pub tracks: u8,
}

/// A railway (TERRAIN.md §5.5): its grade is held to a railway's gentle limit by the baker.
#[derive(Debug, Clone, PartialEq)]
pub struct Railway {
    pub id: u32,
    pub points: Vec<Vec2>,
    pub props: RailProps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FordBottom {
    Gravel,
    Sand,
    Mud,
}

impl FordBottom {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gravel => "GRAVEL",
            Self::Sand => "SAND",
            Self::Mud => "MUD",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FordProps {
    /// Water depth at the crossing (m) at mean water.
    pub depth_m: f32,
    pub bottom: FordBottom,
}

/// A ford (TERRAIN.md §5.2): the baker keeps the water at most this deep within the river's
/// half-width of the point, and a track over it runs through the water instead of on a deck.
#[derive(Debug, Clone, PartialEq)]
pub struct Ford {
    pub id: u32,
    pub at: Vec2,
    pub props: FordProps,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeProps {
    /// Military load class (TERRAIN.md §5.2).
    pub mlc: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bridge {
    pub id: u32,
    pub points: Vec<Vec2>,
    pub props: BridgeProps,
}

pub use sim_data::BuildingClass;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingProps {
    pub height_m: f32,
    pub class: BuildingClass,
}

/// Building footprint (TERRAIN.md §5.4).
#[derive(Debug, Clone, PartialEq)]
pub struct Building {
    pub id: u32,
    pub ring: Vec<Vec2>,
    pub props: BuildingProps,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiverProps {
    /// Per-vertex channel width (m).
    pub width_m: Vec<f32>,
    /// Per-vertex water depth (m).
    pub depth_m: Vec<f32>,
}

/// River centreline, ordered upstream to downstream.
#[derive(Debug, Clone, PartialEq)]
pub struct River {
    pub id: u32,
    pub points: Vec<Vec2>,
    pub props: RiverProps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoadClass {
    Main,
    Secondary,
    Track,
    /// A town street (M8h1b): paved, drawn as a street, not part of the routed network.
    Street,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadProps {
    pub class: RoadClass,
    pub width_m: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Road {
    pub id: u32,
    pub points: Vec<Vec2>,
    pub props: RoadProps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForestKind {
    Deciduous,
    Coniferous,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForestProps {
    pub kind: ForestKind,
    /// Mean canopy height (m).
    pub height_m: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Forest {
    pub id: u32,
    /// Outer ring (not repeated at the end).
    pub ring: Vec<Vec2>,
    pub props: ForestProps,
}

// --- minimal GeoJSON encoding -------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Collection<P> {
    #[serde(rename = "type")]
    ty: String,
    features: Vec<Feature<P>>,
}

#[derive(Serialize, Deserialize)]
struct Feature<P> {
    #[serde(rename = "type")]
    ty: String,
    id: u32,
    geometry: Geometry,
    properties: P,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
enum Geometry {
    Point { coordinates: Vec2 },
    LineString { coordinates: Vec<Vec2> },
    Polygon { coordinates: Vec<Vec<Vec2>> },
}

fn write_collection<P: Serialize>(path: &Path, items: Vec<(u32, Geometry, P)>) -> Result<()> {
    let c = Collection {
        ty: "FeatureCollection".into(),
        features: items
            .into_iter()
            .map(|(id, geometry, properties)| Feature { ty: "Feature".into(), id, geometry, properties })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&c).map_err(|e| TerrainError::io(path, e))?;
    std::fs::write(path, text).map_err(|e| TerrainError::io(path, e))
}

fn read_collection<P: DeserializeOwned>(path: &Path) -> Result<Vec<(u32, Geometry, P)>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| TerrainError::io(path, e))?;
    let c: Collection<P> = serde_json::from_str(&text).map_err(|e| TerrainError::io(path, e))?;
    Ok(c.features.into_iter().map(|f| (f.id, f.geometry, f.properties)).collect())
}

fn line(path: &Path, g: Geometry) -> Result<Vec<Vec2>> {
    match g {
        Geometry::LineString { coordinates } => Ok(coordinates),
        _ => Err(TerrainError::io(path, "expected LineString")),
    }
}

impl Features {
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir).map_err(|e| TerrainError::io(dir, e))?;
        write_collection(
            &dir.join("rivers.geojson"),
            self.rivers
                .iter()
                .map(|r| (r.id, Geometry::LineString { coordinates: r.points.clone() }, r.props.clone()))
                .collect(),
        )?;
        write_collection(
            &dir.join("roads.geojson"),
            self.roads
                .iter()
                .map(|r| (r.id, Geometry::LineString { coordinates: r.points.clone() }, r.props.clone()))
                .collect(),
        )?;
        write_collection(
            &dir.join("buildings.geojson"),
            self.buildings
                .iter()
                .map(|b| {
                    let mut ring = b.ring.clone();
                    if let Some(&first) = ring.first() {
                        ring.push(first);
                    }
                    (b.id, Geometry::Polygon { coordinates: vec![ring] }, b.props.clone())
                })
                .collect(),
        )?;
        write_collection(
            &dir.join("forests.geojson"),
            self.forests
                .iter()
                .map(|f| {
                    let mut ring = f.ring.clone();
                    if let Some(&first) = ring.first() {
                        ring.push(first); // GeoJSON rings are closed
                    }
                    (f.id, Geometry::Polygon { coordinates: vec![ring] }, f.props.clone())
                })
                .collect(),
        )?;
        let fp = dir.join("fords.geojson");
        if !self.fords.is_empty() {
            write_collection(
                &fp,
                self.fords.iter().map(|f| (f.id, Geometry::Point { coordinates: f.at }, f.props.clone())).collect(),
            )?;
        } else if fp.exists() {
            std::fs::remove_file(&fp).map_err(|e| TerrainError::io(&fp, e))?;
        }
        let lp = dir.join("lakes.geojson");
        if !self.lakes.is_empty() {
            write_collection(
                &lp,
                self.lakes
                    .iter()
                    .map(|l| {
                        let mut ring = l.ring.clone();
                        if let Some(&first) = ring.first() {
                            ring.push(first);
                        }
                        (l.id, Geometry::Polygon { coordinates: vec![ring] }, l.props.clone())
                    })
                    .collect(),
            )?;
        } else if lp.exists() {
            std::fs::remove_file(&lp).map_err(|e| TerrainError::io(&lp, e))?;
        }
        let rp = dir.join("railways.geojson");
        if !self.railways.is_empty() {
            write_collection(
                &rp,
                self.railways
                    .iter()
                    .map(|r| (r.id, Geometry::LineString { coordinates: r.points.clone() }, r.props.clone()))
                    .collect(),
            )?;
        } else if rp.exists() {
            std::fs::remove_file(&rp).map_err(|e| TerrainError::io(&rp, e))?;
        }
        let pp = dir.join("power_lines.geojson");
        if !self.power_lines.is_empty() {
            write_collection(
                &pp,
                self.power_lines
                    .iter()
                    .map(|r| (r.id, Geometry::LineString { coordinates: r.points.clone() }, r.props.clone()))
                    .collect(),
            )?;
        } else if pp.exists() {
            std::fs::remove_file(&pp).map_err(|e| TerrainError::io(&pp, e))?;
        }
        if !self.bridges.is_empty() {
            write_collection(
                &dir.join("bridges.geojson"),
                self.bridges
                    .iter()
                    .map(|b| (b.id, Geometry::LineString { coordinates: b.points.clone() }, b.props.clone()))
                    .collect(),
            )?;
        }
        Ok(())
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let p = dir.join("rivers.geojson");
        let rivers = read_collection::<RiverProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| Ok(River { id, points: line(&p, g)?, props }))
            .collect::<Result<_>>()?;
        let p = dir.join("roads.geojson");
        let roads = read_collection::<RoadProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| Ok(Road { id, points: line(&p, g)?, props }))
            .collect::<Result<_>>()?;
        let p = dir.join("forests.geojson");
        let forests = read_collection::<ForestProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| match g {
                Geometry::Polygon { mut coordinates } if !coordinates.is_empty() => {
                    let mut ring = coordinates.swap_remove(0);
                    if ring.len() > 1 && ring.first() == ring.last() {
                        ring.pop();
                    }
                    Ok(Forest { id, ring, props })
                }
                _ => Err(TerrainError::io(&p, "expected Polygon")),
            })
            .collect::<Result<_>>()?;
        let p = dir.join("buildings.geojson");
        let buildings = read_collection::<BuildingProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| match g {
                Geometry::Polygon { mut coordinates } if !coordinates.is_empty() => {
                    let mut ring = coordinates.swap_remove(0);
                    if ring.len() > 1 && ring.first() == ring.last() {
                        ring.pop();
                    }
                    Ok(Building { id, ring, props })
                }
                _ => Err(TerrainError::io(&p, "expected Polygon")),
            })
            .collect::<Result<_>>()?;
        let p = dir.join("bridges.geojson");
        let bridges = if p.exists() {
            read_collection::<BridgeProps>(&p)?
                .into_iter()
                .map(|(id, g, props)| Ok(Bridge { id, points: line(&p, g)?, props }))
                .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let p = dir.join("fords.geojson");
        let fords = read_collection::<FordProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| match g {
                Geometry::Point { coordinates } => Ok(Ford { id, at: coordinates, props }),
                _ => Err(TerrainError::io(&p, "expected Point")),
            })
            .collect::<Result<_>>()?;
        let p = dir.join("lakes.geojson");
        let lakes = read_collection::<LakeProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| match g {
                Geometry::Polygon { mut coordinates } if !coordinates.is_empty() => {
                    let mut ring = coordinates.swap_remove(0);
                    if ring.len() > 1 && ring.first() == ring.last() {
                        ring.pop();
                    }
                    Ok(Lake { id, ring, props })
                }
                _ => Err(TerrainError::io(&p, "expected Polygon")),
            })
            .collect::<Result<_>>()?;
        let p = dir.join("railways.geojson");
        let railways = read_collection::<RailProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| Ok(Railway { id, points: line(&p, g)?, props }))
            .collect::<Result<_>>()?;
        let p = dir.join("power_lines.geojson");
        let power_lines = read_collection::<PowerLineProps>(&p)?
            .into_iter()
            .map(|(id, g, props)| Ok(PowerLine { id, points: line(&p, g)?, props }))
            .collect::<Result<_>>()?;
        Ok(Self { rivers, roads, forests, buildings, bridges, fords, lakes, railways, power_lines })
    }

    /// Next free feature id (ids are unique across all feature kinds).
    pub fn next_id(&self) -> u32 {
        let r = self.rivers.iter().map(|f| f.id);
        let d = self.roads.iter().map(|f| f.id);
        let f = self.forests.iter().map(|f| f.id);
        let b = self.buildings.iter().map(|b| b.id);
        let g = self.bridges.iter().map(|b| b.id);
        let o = self.fords.iter().map(|b| b.id);
        let l = self.lakes.iter().map(|b| b.id);
        let y = self.railways.iter().map(|b| b.id);
        let w = self.power_lines.iter().map(|b| b.id);
        r.chain(d).chain(f).chain(b).chain(g).chain(o).chain(l).chain(y).chain(w).max().map_or(1, |m| m + 1)
    }
}
