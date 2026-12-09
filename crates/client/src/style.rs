//! Tactical display palette (DESIGN.md §10.1): dark, low saturation; affiliation colours
//! desaturated; colour is never the only cue (frame shapes differ too).

use crate::render::Rgba;

pub const BG: Rgba = Rgba(10, 14, 16, 255);
/// Opaque, so map overlays never show through the HUD (playtest 2026-12-09 M6).
pub const PANEL: Rgba = Rgba(14, 20, 22, 255);
pub const PANEL_EDGE: Rgba = Rgba(60, 80, 70, 255);
pub const TEXT: Rgba = Rgba(170, 196, 168, 255);
pub const TEXT_DIM: Rgba = Rgba(110, 130, 112, 255);
pub const AMBER: Rgba = Rgba(214, 170, 90, 255);
/// Disabled controls.
pub const TEXT_OFF: Rgba = Rgba(70, 82, 72, 255);

// HUD controls: flat, dark, outlined; the active state uses the selection colour (and an
// outline change), so it does not rely on colour alone.
pub const BUTTON: Rgba = Rgba(20, 28, 30, 240);
pub const BUTTON_HOVER: Rgba = Rgba(32, 44, 44, 245);
pub const BUTTON_ACTIVE: Rgba = Rgba(48, 52, 36, 250);
pub const TOOLTIP: Rgba = Rgba(8, 12, 14, 245);

pub const CONTOUR_INDEX: Rgba = Rgba(150, 140, 104, 200);
pub const CONTOUR: Rgba = Rgba(120, 116, 90, 140);
pub const CONTOUR_SUPP: Rgba = Rgba(110, 106, 84, 90);
pub const GRID: Rgba = Rgba(120, 150, 130, 70);
pub const GRID_LABEL: Rgba = Rgba(140, 170, 150, 200);
pub const WATER: Rgba = Rgba(90, 130, 160, 230);
pub const ROAD: Rgba = Rgba(186, 176, 150, 220);
pub const ROAD_FILL: Rgba = Rgba(40, 40, 36, 255);
/// Town streets: thinner and dimmer than roads so blocks stay readable.
pub const STREET: Rgba = Rgba(150, 144, 126, 170);
pub const TRACK: Rgba = Rgba(150, 140, 116, 200);
pub const BUILDING: Rgba = Rgba(58, 58, 56, 255);
pub const BUILDING_EDGE: Rgba = Rgba(150, 146, 132, 220);
pub const FOREST_EDGE: Rgba = Rgba(110, 150, 110, 200);

pub const FRIENDLY: Rgba = Rgba(110, 170, 210, 255);
pub const HOSTILE: Rgba = Rgba(210, 110, 100, 255);
pub const ROUTE: Rgba = Rgba(110, 170, 210, 160);
/// Route being drafted (not yet sent).
pub const ROUTE_DRAFT: Rgba = Rgba(230, 200, 120, 220);
pub const SELECT: Rgba = Rgba(230, 220, 160, 255);

pub const EDIT_CURSOR: Rgba = Rgba(230, 200, 120, 200);

pub const FONT: i32 = 10;
pub const FONT_S: i32 = 12;
pub const FONT_L: i32 = 20;
/// Menu entries.
pub const FONT_M: i32 = 16;
/// Title screen.
pub const FONT_TITLE: i32 = 48;
pub const FONT_XL: i32 = 32;

// ---------------------------------------------------------------- map themes (DESIGN.md §14 #46)

/// How the map itself is drawn; the HUD is the same in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapTheme {
    /// The dark tactical display (default).
    NightOps,
    /// A printed 1:50 000 sheet: cream paper, brown contours, blue water, black grid; own and
    /// enemy markings in dark ink as on an acetate overlay.
    Paper,
}

impl MapTheme {
    pub fn label(self) -> &'static str {
        match self {
            MapTheme::NightOps => "NIGHT OPS",
            MapTheme::Paper => "PAPER MAP",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            MapTheme::NightOps => "night",
            MapTheme::Paper => "paper",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        [MapTheme::NightOps, MapTheme::Paper].into_iter().find(|t| t.key() == k)
    }

    pub fn next(self) -> Self {
        match self {
            MapTheme::NightOps => MapTheme::Paper,
            MapTheme::Paper => MapTheme::NightOps,
        }
    }
}

static THEME: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_map_theme(t: MapTheme) {
    THEME.store(t as u8, std::sync::atomic::Ordering::Relaxed);
}

pub fn map_theme() -> MapTheme {
    if THEME.load(std::sync::atomic::Ordering::Relaxed) == MapTheme::Paper as u8 {
        MapTheme::Paper
    } else {
        MapTheme::NightOps
    }
}

/// Colours of the map overlays drawn by `view.rs`.
pub struct MapStyle {
    pub contour_index: Rgba,
    pub contour: Rgba,
    pub contour_supp: Rgba,
    pub grid: Rgba,
    pub grid_label: Rgba,
    pub water: Rgba,
    pub road: Rgba,
    pub road_fill: Rgba,
    pub street: Rgba,
    pub track: Rgba,
    pub building: Rgba,
    pub building_edge: Rgba,
    pub forest_edge: Rgba,
    /// Outside the map edge.
    pub void: Rgba,
    pub base: terrain::shade::MapPalette,
}

pub const NIGHT_MAP: MapStyle = MapStyle {
    contour_index: CONTOUR_INDEX,
    contour: CONTOUR,
    contour_supp: CONTOUR_SUPP,
    grid: GRID,
    grid_label: GRID_LABEL,
    water: WATER,
    road: ROAD,
    road_fill: ROAD_FILL,
    street: STREET,
    track: TRACK,
    building: BUILDING,
    building_edge: BUILDING_EDGE,
    forest_edge: FOREST_EDGE,
    void: BG,
    base: terrain::shade::NIGHT,
};

/// Topographic sheet colours (brown relief, blue hydrography, black culture, green vegetation).
pub const PAPER_MAP: MapStyle = MapStyle {
    contour_index: Rgba(150, 96, 52, 230),
    contour: Rgba(170, 120, 76, 170),
    contour_supp: Rgba(180, 136, 96, 110),
    grid: Rgba(40, 40, 40, 90),
    grid_label: Rgba(30, 30, 30, 230),
    water: Rgba(40, 110, 170, 240),
    road: Rgba(120, 40, 20, 240),
    road_fill: Rgba(236, 150, 70, 255),
    street: Rgba(90, 80, 70, 200),
    track: Rgba(80, 70, 60, 220),
    building: Rgba(70, 66, 62, 255),
    building_edge: Rgba(30, 28, 26, 230),
    forest_edge: Rgba(70, 120, 60, 220),
    void: Rgba(200, 196, 180, 255),
    base: terrain::shade::PAPER,
};

pub fn map() -> &'static MapStyle {
    match map_theme() {
        MapTheme::NightOps => &NIGHT_MAP,
        MapTheme::Paper => &PAPER_MAP,
    }
}

/// Colour transform for markings drawn on the map (symbols, routes, graphics, labels): none on the
/// night display; on paper, light-on-dark colours become dark ink of the same hue.
pub fn world_ink() -> Option<fn(Rgba) -> Rgba> {
    match map_theme() {
        MapTheme::NightOps => None,
        MapTheme::Paper => Some(paper_ink),
    }
}

fn paper_ink(c: Rgba) -> Rgba {
    let (r, g, b) = (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    // Lightness flipped (light marks become dark ink); hue and saturation kept, saturation lifted.
    let l2 = (1.0 - l * 0.95).clamp(0.12, 0.92);
    let (h, s) = if max == min {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h / 6.0, (s * 1.3).min(1.0))
    };
    let hue = |p: f32, q: f32, mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let (r2, g2, b2) = if s == 0.0 {
        (l2, l2, l2)
    } else {
        let q = if l2 < 0.5 { l2 * (1.0 + s) } else { l2 + s - l2 * s };
        let p = 2.0 * l2 - q;
        (hue(p, q, h + 1.0 / 3.0), hue(p, q, h), hue(p, q, h - 1.0 / 3.0))
    };
    Rgba((r2 * 255.0) as u8, (g2 * 255.0) as u8, (b2 * 255.0) as u8, c.3)
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn paper_ink_darkens_light_marks_and_keeps_hue() {
        let f = paper_ink(FRIENDLY);
        assert!(f.0 < FRIENDLY.0 && f.2 > f.0, "dark blue: {f:?}");
        let h = paper_ink(HOSTILE);
        assert!(h.0 > h.1 && h.0 > h.2 && h.0 < HOSTILE.0, "dark red: {h:?}");
        assert_eq!(paper_ink(FRIENDLY).3, FRIENDLY.3, "alpha kept");
    }
}

/// Colour-vision deficiency check (J3): the cues that matter stay apart under simulated
/// protanopia, deuteranopia and tritanopia, and readable against the background. Shapes and text
/// remain the primary cue (CLAUDE.md visual style); this guards the colour layer.
#[cfg(test)]
mod colour_blind_tests {
    use super::*;

    fn lin(c: u8) -> f64 {
        let v = c as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }

    fn srgb(v: f64) -> f64 {
        let v = v.clamp(0.0, 1.0);
        255.0 * if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    }

    /// Viénot, Brettel and Mollon (1999) dichromat simulation in linear RGB (protan, deutan), and
    /// the Brettel-style tritan approximation used by common simulators.
    fn simulate(c: Rgba, kind: usize) -> [f64; 3] {
        let (r, g, b) = (lin(c.0), lin(c.1), lin(c.2));
        let m: [[f64; 3]; 3] = match kind {
            0 => [[0.11238, 0.88762, 0.0], [0.11238, 0.88762, 0.0], [0.00401, -0.00401, 1.0]],
            1 => [[0.29275, 0.70725, 0.0], [0.29275, 0.70725, 0.0], [-0.02234, 0.02234, 1.0]],
            _ => [[1.0, 0.14461, -0.14461], [0.0, 0.85924, 0.14076], [0.0, 0.85924, 0.14076]],
        };
        let v = [
            m[0][0] * r + m[0][1] * g + m[0][2] * b,
            m[1][0] * r + m[1][1] * g + m[1][2] * b,
            m[2][0] * r + m[2][1] * g + m[2][2] * b,
        ];
        [srgb(v[0]), srgb(v[1]), srgb(v[2])]
    }

    fn d(a: [f64; 3], b: [f64; 3]) -> f64 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    fn luminance(c: [f64; 3]) -> f64 {
        0.2126 * lin(c[0] as u8) + 0.7152 * lin(c[1] as u8) + 0.0722 * lin(c[2] as u8)
    }

    #[test]
    fn cues_survive_colour_vision_deficiencies() {
        for kind in 0..3 {
            let f = simulate(FRIENDLY, kind);
            let h = simulate(HOSTILE, kind);
            let s = simulate(SELECT, kind);
            assert!(d(f, h) > 40.0, "friendly vs hostile, kind {kind}: {f:?} {h:?}");
            assert!(d(f, s) > 40.0, "friendly vs selection, kind {kind}");
            let bg = luminance(simulate(BG, kind));
            for (name, c) in [("friendly", f), ("hostile", h), ("selection", s), ("text", simulate(TEXT, kind))] {
                let ratio = (luminance(c) + 0.05) / (bg + 0.05);
                assert!(ratio > 4.5, "{name} on background, kind {kind}: contrast {ratio:.1}");
            }
        }
    }
}
