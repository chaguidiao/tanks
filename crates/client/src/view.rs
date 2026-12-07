//! Camera and the tactical map display: base raster layers, contours, grid, vector features.

use sim_data::TerrainData;
use terrain::BakedMap;
use terrain::contour::ContourKind;
use terrain::features::RoadClass;
use terrain::shade::{self, CellRect};

use crate::hud::Rect;
use crate::render::{Frame, Gfx, Layer, P2, Rgba, Tex};
use crate::style;

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub centre: [f64; 2],
    /// Metres per screen pixel.
    pub mpp: f64,
    pub screen: P2,
}

impl Camera {
    pub fn to_screen(self, p: [f64; 2]) -> P2 {
        [
            ((p[0] - self.centre[0]) / self.mpp) as f32 + self.screen[0] / 2.0,
            self.screen[1] / 2.0 - ((p[1] - self.centre[1]) / self.mpp) as f32,
        ]
    }

    pub fn to_world(self, s: P2) -> [f64; 2] {
        [
            self.centre[0] + (s[0] - self.screen[0] / 2.0) as f64 * self.mpp,
            self.centre[1] - (s[1] - self.screen[1] / 2.0) as f64 * self.mpp,
        ]
    }

    /// Zoom by `factor` keeping the world point under `s` fixed.
    pub fn zoom_at(&mut self, s: P2, factor: f64) {
        let before = self.to_world(s);
        self.mpp = (self.mpp * factor).clamp(0.05, 40.0);
        let after = self.to_world(s);
        self.centre[0] += before[0] - after[0];
        self.centre[1] += before[1] - after[1];
    }

    pub fn pan_px(&mut self, d: P2) {
        self.centre[0] -= d[0] as f64 * self.mpp;
        self.centre[1] += d[1] as f64 * self.mpp;
    }

    /// Visible world rectangle (xmin, ymin, xmax, ymax).
    pub fn view(self) -> [f64; 4] {
        let a = self.to_world([0.0, self.screen[1]]);
        let b = self.to_world([self.screen[0], 0.0]);
        [a[0], a[1], b[0], b[1]]
    }

    pub fn fit(&mut self, w_m: f64, h_m: f64) {
        self.centre = [w_m / 2.0, h_m / 2.0];
        self.mpp = (w_m / self.screen[0] as f64).max(h_m / self.screen[1] as f64) * 1.05;
    }

    /// As `fit`, into the area between the top bar and the bottom band, so nothing of the map
    /// (and none of the player's force) starts behind the panels.
    pub fn fit_free(&mut self, w_m: f64, h_m: f64) {
        let (top, bottom) = (crate::hud::TOP_H, crate::hud::band_y(self.screen));
        self.mpp = (w_m / self.screen[0] as f64).max(h_m / (bottom - top) as f64) * 1.03;
        let shift = (self.screen[1] / 2.0 - (top + bottom) / 2.0) as f64 * self.mpp;
        self.centre = [w_m / 2.0, h_m / 2.0 - shift];
    }
}

/// Overview map: the whole terrain fitted (aspect kept) into a screen frame.
#[derive(Debug, Clone, Copy)]
pub struct Minimap {
    /// Image rectangle on screen (inside the frame).
    pub r: Rect,
    pub w_m: f64,
    pub h_m: f64,
}

impl Minimap {
    pub fn new(frame: Rect, w_m: f64, h_m: f64) -> Self {
        let s = (frame.w as f64 / w_m).min(frame.h as f64 / h_m);
        let (w, h) = ((w_m * s) as f32, (h_m * s) as f32);
        Self { r: Rect::new(frame.x + (frame.w - w) / 2.0, frame.y + (frame.h - h) / 2.0, w, h), w_m, h_m }
    }

    pub fn to_px(self, p: [f64; 2]) -> P2 {
        [self.r.x + (p[0] / self.w_m) as f32 * self.r.w, self.r.y + self.r.h - (p[1] / self.h_m) as f32 * self.r.h]
    }

    pub fn to_world(self, s: P2) -> [f64; 2] {
        [((s[0] - self.r.x) / self.r.w) as f64 * self.w_m, ((self.r.y + self.r.h - s[1]) / self.r.h) as f64 * self.h_m]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseLayer {
    Tactical,
    Slope,
    Trafficability,
    LandCover,
}

impl BaseLayer {
    pub fn label(self) -> &'static str {
        match self {
            BaseLayer::Tactical => "RELIEF",
            BaseLayer::Slope => "SLOPE",
            BaseLayer::Trafficability => "GO/SLOW-GO/NO-GO",
            BaseLayer::LandCover => "LAND COVER",
        }
    }
}

pub struct MapView {
    pub base: BaseLayer,
    pub contours: bool,
    pub grid: bool,
    pub features: bool,
    /// Vehicle class shown by the trafficability layer.
    pub traffic_class: String,
    textures: [Option<Tex>; 4],
    /// Analysis overlay (viewshed) with its world rectangle (xmin, ymin, xmax, ymax).
    pub overlay: Option<(Tex, [f64; 4])>,
    contour_bbox: Vec<[f32; 4]>,
    range: (f32, f32),
    /// Contours and their labels, cached per camera and zoom band (TODO N3).
    contour_cache: Layer,
    /// Bumped when the baked map changes (the cache key).
    generation: u64,
}

fn slot(b: BaseLayer) -> usize {
    b as usize
}

/// RGBA image of a base layer (pure CPU work, safe on a worker thread).
pub fn build_layer(base: BaseLayer, traffic_class: &str, baked: &BakedMap, td: &TerrainData) -> Vec<u8> {
    let hf = &baked.elevation;
    match base {
        BaseLayer::Tactical => shade::tactical_with(
            hf,
            &baked.landcover,
            &baked.water_depth,
            td,
            hf.min_max(),
            CellRect::full(hf.z.w, hf.z.h),
            &crate::style::map().base,
        ),
        BaseLayer::Slope => shade::slope_view(hf),
        BaseLayer::LandCover => shade::landcover_view(&baked.landcover, td),
        BaseLayer::Trafficability => match baked.mobility(traffic_class).or(baked.mobility.first()) {
            Some(m) => {
                let r = (m.class.cross_country_speed / terrain::mobility::SPEED_QUANTUM) as u8;
                shade::trafficability_view(&m.speed, r)
            }
            None => shade::slope_view(hf),
        },
    }
}

impl MapView {
    pub fn new(baked: &BakedMap, traffic_class: &str) -> Self {
        let mut v = Self {
            base: BaseLayer::Tactical,
            contours: true,
            grid: true,
            features: true,
            traffic_class: traffic_class.to_owned(),
            textures: [None, None, None, None],
            overlay: None,
            contour_bbox: Vec::new(),
            range: (0.0, 1.0),
            contour_cache: Layer::default(),
            generation: 0,
        };
        v.invalidate(baked);
        v
    }

    /// Call after the baked map changed: textures are rebuilt lazily.
    pub fn invalidate(&mut self, baked: &BakedMap) {
        self.textures = [None, None, None, None];
        self.range = baked.elevation.min_max();
        self.generation += 1;
        self.contour_cache.invalidate();
        self.contour_bbox = baked
            .contours
            .iter()
            .map(|c| {
                c.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
                    [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
                })
            })
            .collect();
    }

    fn build(&self, baked: &BakedMap, td: &TerrainData) -> Vec<u8> {
        build_layer(self.base, &self.traffic_class, baked, td)
    }

    /// Swap in a new baked map whose `base` layer image was built off the UI thread
    /// (`build_layer`): the existing texture is updated in place, other layers rebuild lazily.
    pub fn replace_map(&mut self, gfx: &mut Gfx, baked: &BakedMap, base: BaseLayer, img: &[u8]) {
        let s = slot(base);
        let keep = self.textures[s].take().filter(|t| t.w == baked.elevation.z.w && t.h == baked.elevation.z.h);
        self.invalidate(baked);
        self.textures[s] = Some(match keep {
            Some(mut t) => {
                gfx.update(&mut t, img);
                t
            }
            None => gfx.texture(baked.elevation.z.w, baked.elevation.z.h, img),
        });
    }

    pub fn ensure(&mut self, gfx: &mut Gfx, baked: &BakedMap, td: &TerrainData) {
        let s = slot(self.base);
        if self.textures[s].is_none() {
            let img = self.build(baked, td);
            self.textures[s] = Some(gfx.texture(baked.elevation.z.w, baked.elevation.z.h, &img));
        }
    }

    /// Live preview of an edited cell rectangle on the tactical layer (other layers are dropped).
    pub fn refresh_rect(&mut self, gfx: &mut Gfx, baked: &BakedMap, td: &TerrainData, r: CellRect) {
        for (k, t) in self.textures.iter_mut().enumerate() {
            if k != slot(BaseLayer::Tactical) {
                *t = None;
            }
        }
        if let Some(t) = &mut self.textures[slot(BaseLayer::Tactical)] {
            let pal = &crate::style::map().base;
            let img =
                shade::tactical_with(&baked.elevation, &baked.landcover, &baked.water_depth, td, self.range, r, pal);
            let h = baked.elevation.z.h;
            gfx.update_rect(t, r.i0, h - r.j1, r.w(), r.h(), &img);
        }
    }

    pub fn draw(&self, f: &mut Frame, cam: &Camera, baked: &BakedMap) {
        let (w_m, h_m) = (baked.manifest.width_m(), baked.manifest.height_m());
        if let Some(t) = &self.textures[slot(self.base)] {
            let a = cam.to_screen([0.0, h_m]);
            let b = cam.to_screen([w_m, 0.0]);
            f.texture(t, a[0], a[1], b[0] - a[0], b[1] - a[1], crate::render::Rgba(255, 255, 255, 255));
        }
        if let Some((t, r)) = &self.overlay {
            let a = cam.to_screen([r[0], r[3]]);
            let b = cam.to_screen([r[2], r[1]]);
            f.texture(t, a[0], a[1], b[0] - a[0], b[1] - a[1], crate::render::Rgba(255, 255, 255, 255));
        }
        if self.features {
            draw_features(f, cam, baked);
        }
        if self.contours {
            let key = self.contour_key(cam, baked);
            f.cached(&self.contour_cache, key, |f| self.draw_contours(f, cam, baked));
        }
        if self.grid {
            draw_grid(f, cam, w_m, h_m);
        }
    }

    /// The current base layer, whole map, into the minimap; plus the camera's view rectangle.
    pub fn draw_minimap(&self, f: &mut Frame, m: &Minimap, cam: &Camera) {
        if let Some(t) = &self.textures[slot(self.base)] {
            f.texture(t, m.r.x, m.r.y, m.r.w, m.r.h, Rgba(200, 200, 200, 255));
        }
        f.rect_lines(m.r.x, m.r.y, m.r.w, m.r.h, style::PANEL_EDGE);
        let v = cam.view();
        let a = m.to_px([v[0].max(0.0), v[3].min(m.h_m)]);
        let b = m.to_px([v[2].min(m.w_m), v[1].max(0.0)]);
        if b[0] > a[0] && b[1] > a[1] {
            f.rect_lines(a[0], a[1], b[0] - a[0], b[1] - a[1], style::SELECT);
        }
    }

    /// What the contour image depends on: the camera (a pan or zoom redraws; the zoom band,
    /// which picks the contour classes and labels, follows from the scale), the map and the
    /// theme. A still camera reuses the image.
    fn contour_key(&self, cam: &Camera, baked: &BakedMap) -> u64 {
        let mut h = terrain::hash::StableHasher::new();
        h.f64(cam.centre[0]);
        h.f64(cam.centre[1]);
        h.f64(cam.mpp);
        h.f64(f64::from(cam.screen[0]));
        h.f64(f64::from(cam.screen[1]));
        h.u64(self.generation);
        h.u64(baked.contours.len() as u64);
        h.u64(style::map() as *const _ as usize as u64);
        h.finish()
    }

    /// Contour redraws so far (the cache works when this stays put while the camera is still).
    pub fn contour_redraws(&self) -> u64 {
        self.contour_cache.redraws()
    }

    fn draw_contours(&self, f: &mut Frame, cam: &Camera, baked: &BakedMap) {
        let v = cam.view();
        let show_inter = cam.mpp < 10.0;
        let show_supp = cam.mpp < 1.6;
        let label = cam.mpp < 3.0;
        for (c, bb) in baked.contours.iter().zip(&self.contour_bbox) {
            let (color, width) = match c.kind {
                ContourKind::Index => (style::map().contour_index, 1.6),
                ContourKind::Intermediate if show_inter => (style::map().contour, 1.0),
                ContourKind::Supplementary if show_supp => (style::map().contour_supp, 1.0),
                _ => continue,
            };
            if (bb[2] as f64) < v[0] || (bb[0] as f64) > v[2] || (bb[3] as f64) < v[1] || (bb[1] as f64) > v[3] {
                continue;
            }
            let mut prev = cam.to_screen([c.points[0][0] as f64, c.points[0][1] as f64]);
            for p in c.points.iter().skip(1) {
                let s = cam.to_screen([p[0] as f64, p[1] as f64]);
                f.line(prev, s, width, color);
                prev = s;
            }
            if c.closed {
                let s = cam.to_screen([c.points[0][0] as f64, c.points[0][1] as f64]);
                f.line(prev, s, width, color);
            }
            if label && c.kind == ContourKind::Index && c.points.len() > 2 {
                let p = c.points[c.points.len() / 2];
                let s = cam.to_screen([p[0] as f64, p[1] as f64]);
                f.text(&format!("{:.0}", c.level), s[0] + 2.0, s[1] - 5.0, style::FONT, style::map().contour_index);
            }
        }
    }
}

fn polyline(f: &mut Frame, cam: &Camera, pts: &[[f64; 2]], width: f32, c: crate::render::Rgba) {
    for w in pts.windows(2) {
        f.line(cam.to_screen(w[0]), cam.to_screen(w[1]), width, c);
    }
}

fn draw_buildings(f: &mut Frame, cam: &Camera, baked: &BakedMap) {
    if cam.mpp > 4.0 {
        return;
    }
    let v = cam.view();
    for b in &baked.features.buildings {
        let Some(p0) = b.ring.first() else { continue };
        if p0[0] < v[0] - 30.0 || p0[0] > v[2] + 30.0 || p0[1] < v[1] - 30.0 || p0[1] > v[3] + 30.0 {
            continue;
        }
        let pts: Vec<P2> = b.ring.iter().map(|&p| cam.to_screen(p)).collect();
        f.poly(&pts, style::map().building);
        for k in 0..pts.len() {
            f.line(pts[k], pts[(k + 1) % pts.len()], 1.0, style::map().building_edge);
        }
    }
}

fn draw_features(f: &mut Frame, cam: &Camera, baked: &BakedMap) {
    draw_buildings(f, cam, baked);
    for r in &baked.features.rivers {
        let w = r.props.width_m.iter().copied().fold(0.0f32, f32::max) as f64;
        polyline(f, cam, &r.points, ((w / cam.mpp) as f32).max(1.2), style::map().water);
    }
    for f_ in &baked.features.forests {
        let mut ring = f_.ring.clone();
        if let Some(&p) = ring.first() {
            ring.push(p);
        }
        polyline(f, cam, &ring, 1.0, style::map().forest_edge);
    }
    for r in &baked.features.roads {
        let w_px = (r.props.width_m as f64 / cam.mpp) as f32;
        match r.props.class {
            RoadClass::Main => {
                // Thin double line: light casing, dark fill.
                polyline(f, cam, &r.points, (w_px + 2.0).max(3.0), style::map().road);
                polyline(f, cam, &r.points, w_px.max(1.0), style::map().road_fill);
            }
            RoadClass::Secondary => polyline(f, cam, &r.points, w_px.max(1.5), style::map().road),
            RoadClass::Street => polyline(f, cam, &r.points, w_px.max(1.0), style::map().street),
            RoadClass::Track => {
                // Dashed.
                for (k, w) in r.points.windows(2).enumerate() {
                    if k % 2 == 0 {
                        f.line(cam.to_screen(w[0]), cam.to_screen(w[1]), w_px.max(1.0), style::map().track);
                    }
                }
            }
        }
    }
    // Lakes (H2): the shore in the water colour (the fill is the base layer's water).
    for l in &baked.features.lakes {
        let mut ring = l.ring.clone();
        if let Some(&p) = ring.first() {
            ring.push(p);
        }
        polyline(f, cam, &ring, 1.5, style::map().water);
    }
    // Railways (H2): a line with cross ticks every 60 m (as on a topographic sheet).
    for r in &baked.features.railways {
        polyline(f, cam, &r.points, 2.0, style::map().track);
        if cam.mpp < 8.0 {
            let mut carry = 0.0;
            for s in r.points.windows(2) {
                let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                let len = dx.hypot(dy);
                if len < 1e-6 {
                    continue;
                }
                let (ux, uy) = (dx / len, dy / len);
                let tick = 4.0 * cam.mpp;
                let mut t = carry;
                while t < len {
                    let p = [s[0][0] + ux * t, s[0][1] + uy * t];
                    let a = cam.to_screen([p[0] - uy * tick, p[1] + ux * tick]);
                    let b = cam.to_screen([p[0] + uy * tick, p[1] - ux * tick]);
                    f.line(a, b, 1.5, style::map().track);
                    t += 60.0;
                }
                carry = t - len;
            }
        }
    }
    // Power lines (AS7, TERRAIN.md §5.7): a thin line with a pylon dot at each pylon and, close
    // in, the wire height (helicopters climb over it).
    for l in &baked.features.power_lines {
        polyline(f, cam, &l.points, 1.0, style::map().track);
        if cam.mpp < 8.0 {
            for &p in &l.points {
                let q = cam.to_screen(p);
                f.rect(q[0] - 2.0, q[1] - 2.0, 4.0, 4.0, style::map().track);
            }
        }
        if cam.mpp < 3.0
            && let Some(w) = l.points.windows(2).nth(l.points.len() / 2)
        {
            let m = cam.to_screen([(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0]);
            f.text(&format!("WIRES {:.0}M", l.props.wire_height_m), m[0] + 4.0, m[1] + 2.0, 10, style::map().track);
        }
    }
    draw_fords(f, cam, baked);
}

/// Fords (TODO D7, TERRAIN.md §5.2): two short bars across the river in the culture colour, as on
/// a topographic sheet, and from 3 m per pixel a label with the depth and bottom
/// (`FORD 0.6M GRAVEL`). Colours come from the map theme, so both themes read.
fn draw_fords(f: &mut Frame, cam: &Camera, baked: &BakedMap) {
    let v = cam.view();
    for fd in &baked.features.fords {
        let p = fd.at;
        if p[0] < v[0] - 50.0 || p[0] > v[2] + 50.0 || p[1] < v[1] - 50.0 || p[1] > v[3] + 50.0 {
            continue;
        }
        // Direction of the nearest river segment (flow direction); bars cross it.
        let mut best = (f64::INFINITY, [1.0, 0.0], 8.0);
        for r in &baked.features.rivers {
            for (k, s) in r.points.windows(2).enumerate() {
                let d = terrain::raster::seg_dist(p, s[0], s[1]);
                if d < best.0 {
                    let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                    let l = dx.hypot(dy).max(1e-6);
                    let wd = r.props.width_m.get(k).copied().unwrap_or(8.0) as f64;
                    best = (d, [dx / l, dy / l], wd);
                }
            }
        }
        let (dir, wd) = (best.1, best.2);
        let nrm = [-dir[1], dir[0]];
        // Bars reach 8 px beyond each bank and stand 6 px apart, so they read at any zoom.
        let half = wd / 2.0 + 8.0 * cam.mpp;
        let sp = 3.0 * cam.mpp;
        let c = style::map().track;
        for sgn in [-1.0, 1.0] {
            let q = [p[0] + dir[0] * sp * sgn, p[1] + dir[1] * sp * sgn];
            let a = cam.to_screen([q[0] - nrm[0] * half, q[1] - nrm[1] * half]);
            let b = cam.to_screen([q[0] + nrm[0] * half, q[1] + nrm[1] * half]);
            f.line(a, b, 2.0, c);
        }
        if cam.mpp < 3.0 {
            // Beside the bar end on the right, clear of the river line.
            let e = [p[0] + nrm[0] * half, p[1] + nrm[1] * half];
            let w = [p[0] - nrm[0] * half, p[1] - nrm[1] * half];
            let (se, sw) = (cam.to_screen(e), cam.to_screen(w));
            let s = if se[0] >= sw[0] { se } else { sw };
            let label = format!("FORD {:.1}M {}", fd.props.depth_m, fd.props.bottom.label());
            f.text(&label, s[0] + 4.0, s[1] - 6.0, style::FONT_S, style::map().grid_label);
        }
    }
}

fn draw_grid(f: &mut Frame, cam: &Camera, w_m: f64, h_m: f64) {
    let step = if cam.mpp > 12.0 { 2000.0 } else { 1000.0 };
    let v = cam.view();
    let mut x = (v[0].max(0.0) / step).floor() * step;
    while x <= v[2].min(w_m) {
        let a = cam.to_screen([x, 0.0f64.max(v[1])]);
        let b = cam.to_screen([x, h_m.min(v[3])]);
        f.line(a, b, 1.0, style::map().grid);
        f.text(
            &format!("{:02}", (x / 1000.0) as i64),
            a[0] + 2.0,
            crate::hud::TOP_H + 4.0,
            style::FONT,
            style::map().grid_label,
        );
        x += step;
    }
    let mut y = (v[1].max(0.0) / step).floor() * step;
    while y <= v[3].min(h_m) {
        let a = cam.to_screen([0.0f64.max(v[0]), y]);
        let b = cam.to_screen([w_m.min(v[2]), y]);
        f.line(a, b, 1.0, style::map().grid);
        f.text(&format!("{:02}", (y / 1000.0) as i64), 4.0, a[1] - 11.0, style::FONT, style::map().grid_label);
        y += step;
    }
}
