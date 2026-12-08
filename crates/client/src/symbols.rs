//! NATO symbology subset (MIL-STD-2525D / APP-6D) drawn from primitives: frame shape encodes
//! affiliation (rectangle friendly, diamond hostile; arches for aircraft), the ellipse is the
//! armour icon, the crossed diagonals the infantry icon, an aircraft or a bow tie the fixed- and
//! rotary-wing icons.

use crate::render::{Frame, P2, Rgba};
use crate::style;
use crate::view::Camera;

const W: f32 = 26.0;
const H: f32 = 17.0;

pub fn friendly_armour(f: &mut Frame, p: P2, c: Rgba) {
    f.rect(p[0] - W / 2.0, p[1] - H / 2.0, W, H, Rgba(10, 18, 24, 200));
    f.rect_lines(p[0] - W / 2.0, p[1] - H / 2.0, W, H, c);
    f.rect_lines(p[0] - W / 2.0 + 1.0, p[1] - H / 2.0 + 1.0, W - 2.0, H - 2.0, c);
    f.ellipse_lines(p, W * 0.32, H * 0.26, c);
}

pub fn hostile_armour(f: &mut Frame, p: P2, c: Rgba) {
    let r = H * 0.9;
    let pts = [[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]];
    for k in 0..4 {
        f.line(pts[k], pts[(k + 1) % 4], 2.0, c);
    }
    f.ellipse_lines(p, r * 0.45, r * 0.28, c);
}

/// Friendly supply vehicle (APP-6D sustainment, supply: a bar across the lower part of the frame).
pub fn friendly_supply(f: &mut Frame, p: P2, c: Rgba) {
    let (x0, y0) = (p[0] - W / 2.0, p[1] - H / 2.0);
    f.rect(x0, y0, W, H, Rgba(10, 18, 24, 200));
    f.rect_lines(x0, y0, W, H, c);
    f.rect_lines(x0 + 1.0, y0 + 1.0, W - 2.0, H - 2.0, c);
    f.line([x0, y0 + H * 0.68], [x0 + W, y0 + H * 0.68], 1.5, c);
}

/// The maintenance icon (APP-6D sustainment, maintenance: a bar with a jaw opening outwards at
/// each end, like a spanner), centred on `p`, `half` = half its length.
fn maintenance_icon(f: &mut Frame, p: P2, half: f32, c: Rgba) {
    let r = half * 0.3;
    let y = p[1];
    // Jaws: half circles with their tips at the ends, bulging towards the middle (open outwards).
    for (tip, s) in [(p[0] - half, 1.0f32), (p[0] + half, -1.0)] {
        let pts: Vec<P2> = (0..=6)
            .map(|k| {
                let a = k as f32 * std::f32::consts::PI / 6.0;
                [tip + s * a.sin() * r, y - a.cos() * r]
            })
            .collect();
        for w in pts.windows(2) {
            f.line(w[0], w[1], 1.5, c);
        }
    }
    f.line([p[0] - half + r, y], [p[0] + half - r, y], 1.5, c);
}

/// Friendly recovery vehicle (APP-6D sustainment, maintenance icon in the frame).
pub fn friendly_recovery(f: &mut Frame, p: P2, c: Rgba) {
    let (x0, y0) = (p[0] - W / 2.0, p[1] - H / 2.0);
    f.rect(x0, y0, W, H, Rgba(10, 18, 24, 200));
    f.rect_lines(x0, y0, W, H, c);
    f.rect_lines(x0 + 1.0, y0 + 1.0, W - 2.0, H - 2.0, c);
    maintenance_icon(f, p, W * 0.36, c);
}

/// Hostile supply vehicle: diamond with the supply bar.
pub fn hostile_supply(f: &mut Frame, p: P2, c: Rgba) {
    let r = H * 0.9;
    let pts = [[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]];
    for k in 0..4 {
        f.line(pts[k], pts[(k + 1) % 4], 2.0, c);
    }
    let y = p[1] + r * 0.35;
    let half = r * 0.65;
    f.line([p[0] - half, y], [p[0] + half, y], 1.5, c);
}

/// Friendly infantry (APP-6D: rectangle with crossed diagonals), drawn at `scale` of the armour
/// frame (squads are smaller than vehicles on the map).
pub fn friendly_infantry(f: &mut Frame, p: P2, c: Rgba, scale: f32) {
    let (w, h) = (W * scale, H * scale);
    let (x0, y0) = (p[0] - w / 2.0, p[1] - h / 2.0);
    f.rect(x0, y0, w, h, Rgba(10, 18, 24, 200));
    f.rect_lines(x0, y0, w, h, c);
    f.line([x0, y0], [x0 + w, y0 + h], 1.5, c);
    f.line([x0, y0 + h], [x0 + w, y0], 1.5, c);
}

/// Hostile infantry: diamond with crossed diagonals, at `scale`.
pub fn hostile_infantry(f: &mut Frame, p: P2, c: Rgba, scale: f32) {
    let r = H * 0.9 * scale;
    let pts = [[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]];
    for k in 0..4 {
        f.line(pts[k], pts[(k + 1) % 4], 2.0, c);
    }
    let d = r * 0.5;
    f.line([p[0] - d, p[1] - d], [p[0] + d, p[1] + d], 1.5, c);
    f.line([p[0] - d, p[1] + d], [p[0] + d, p[1] - d], 1.5, c);
}

/// Anti-armour modifier (APP-6D: an inverted V inside the infantry frame) for anti-tank missile
/// teams and squads seen launching, at `scale`; `friendly` picks the rectangle's or the diamond's
/// proportions.
pub fn anti_armour(f: &mut Frame, p: P2, c: Rgba, scale: f32, friendly: bool) {
    let (dx, dy) = if friendly { (W * scale / 2.0, H * scale / 2.0) } else { (H * 0.45 * scale, H * 0.45 * scale) };
    f.line([p[0] - dx, p[1] + dy], [p[0], p[1] - dy], 1.5, c);
    f.line([p[0], p[1] - dy], [p[0] + dx, p[1] + dy], 1.5, c);
}

/// Squad echelon amplifier: one dot above a frame of half-height `h2`.
pub fn echelon_squad(f: &mut Frame, p: P2, h2: f32, c: Rgba) {
    f.circle([p[0], p[1] - h2 - 4.0], 1.6, c);
}

/// Squads are drawn at this fraction of a vehicle symbol.
pub const SQUAD_SCALE: f32 = 0.75;

/// Field artillery: friendly rectangle or hostile diamond frame with a filled dot (APP-6D).
pub fn field_artillery(f: &mut Frame, p: P2, c: Rgba, friendly: bool) {
    if friendly {
        f.rect(p[0] - W / 2.0, p[1] - H / 2.0, W, H, Rgba(10, 18, 24, 200));
        f.rect_lines(p[0] - W / 2.0, p[1] - H / 2.0, W, H, c);
        f.rect_lines(p[0] - W / 2.0 + 1.0, p[1] - H / 2.0 + 1.0, W - 2.0, H - 2.0, c);
    } else {
        let r = H * 0.9;
        let pts = [[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]];
        for k in 0..4 {
            f.line(pts[k], pts[(k + 1) % 4], 2.0, c);
        }
    }
    f.circle(p, 3.5, c);
}

/// Air frame (APP-6D air dimension): friendly is an arch open at the bottom, hostile a pointed
/// arch with straight sides (plan AIR-SUPPORT §9).
pub fn air_frame(f: &mut Frame, p: P2, c: Rgba, friendly: bool) {
    let (w2, h) = (W / 2.0, H);
    if friendly {
        let n = 16;
        let pts: Vec<P2> = (0..=n)
            .map(|k| {
                let a = std::f32::consts::PI * k as f32 / n as f32;
                [p[0] - w2 * a.cos(), p[1] + h * 0.35 - h * 0.85 * a.sin()]
            })
            .collect();
        for w in pts.windows(2) {
            f.line(w[0], w[1], 2.0, c);
        }
        f.line([p[0] - w2, p[1] + h * 0.35], [p[0] - w2, p[1] + h * 0.6], 2.0, c);
        f.line([p[0] + w2, p[1] + h * 0.35], [p[0] + w2, p[1] + h * 0.6], 2.0, c);
    } else {
        let r = H * 0.9;
        let pts = [
            [p[0] - r, p[1] + r * 0.6],
            [p[0] - r, p[1]],
            [p[0], p[1] - r],
            [p[0] + r, p[1]],
            [p[0] + r, p[1] + r * 0.6],
        ];
        for w in pts.windows(2) {
            f.line(w[0], w[1], 2.0, c);
        }
    }
}

/// Military fixed-wing icon (APP-6D): a stylised aircraft, nose up.
pub fn fixed_wing(f: &mut Frame, p: P2, c: Rgba) {
    f.line([p[0], p[1] - 6.0], [p[0], p[1] + 6.0], 1.5, c);
    f.line([p[0] - 8.0, p[1]], [p[0] + 8.0, p[1] - 1.5], 1.5, c);
    f.line([p[0] - 8.0, p[1] - 1.5], [p[0] + 8.0, p[1]], 1.5, c);
    f.line([p[0] - 3.5, p[1] + 5.0], [p[0] + 3.5, p[1] + 5.0], 1.5, c);
}

/// Military rotary-wing icon (APP-6D): a bow tie.
pub fn rotary_wing(f: &mut Frame, p: P2, c: Rgba) {
    let (w, h) = (8.0, 4.5);
    for s in [-1.0f32, 1.0] {
        f.line([p[0], p[1]], [p[0] + s * w, p[1] - h], 1.5, c);
        f.line([p[0] + s * w, p[1] - h], [p[0] + s * w, p[1] + h], 1.5, c);
        f.line([p[0] + s * w, p[1] + h], [p[0], p[1]], 1.5, c);
    }
}

/// An aircraft symbol: air frame, fixed- or rotary-wing icon and the attack modifier "A"
/// (APP-6D sector 1 modifier, attack/strike).
pub fn aircraft(f: &mut Frame, p: P2, c: Rgba, friendly: bool, helicopter: bool) {
    f.circle(p, 9.0, Rgba(10, 18, 24, 170));
    air_frame(f, p, c, friendly);
    if helicopter {
        rotary_wing(f, [p[0], p[1] + 2.0], c);
    } else {
        fixed_wing(f, [p[0], p[1] + 2.0], c);
    }
    f.text("A", p[0] - 3.0, p[1] - H * 0.55 - 1.0, 9, c);
}

/// Direction-of-movement staff from the symbol centre.
pub fn heading_staff(f: &mut Frame, p: P2, heading: f64, len: f32, c: Rgba) {
    let (s, co) = (heading.sin() as f32, heading.cos() as f32);
    let a = [p[0] + s * (H / 2.0), p[1] - co * (H / 2.0)];
    let b = [p[0] + s * (H / 2.0 + len), p[1] - co * (H / 2.0 + len)];
    f.line(a, b, 1.5, c);
}

/// Unknown affiliation: quatrefoil-like frame (circle with four lobes).
pub fn unknown_frame(f: &mut Frame, p: P2, c: Rgba) {
    f.circle_lines(p, H * 0.6, c);
    for (dx, dy) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)] {
        f.circle_lines([p[0] + dx * H * 0.55, p[1] + dy * H * 0.55], H * 0.32, c);
    }
}

/// A direction-finding fix (E9): a radio heard, not seen. A diamond with a bearing-cross inside
/// and a ring for the position error (`error_px`, at least the symbol's size).
pub fn df_fix(f: &mut Frame, p: P2, error_px: f32, c: Rgba) {
    let r = H * 0.7;
    f.circle_lines(p, error_px.max(r * 1.4), Rgba(c.0, c.1, c.2, c.3 / 2));
    let pts = [[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]];
    for k in 0..4 {
        f.line(pts[k], pts[(k + 1) % 4], 1.5, c);
    }
    f.line([p[0] - r * 0.5, p[1] - r * 0.5], [p[0] + r * 0.5, p[1] + r * 0.5], 1.0, c);
    f.line([p[0] - r * 0.5, p[1] + r * 0.5], [p[0] + r * 0.5, p[1] - r * 0.5], 1.0, c);
}

/// An enemy battery located by radar (F13/F14): the hostile field-artillery diamond, dashed
/// (a location, not a sighting), and a ring for the location error (`error_px`).
pub fn located_battery(f: &mut Frame, p: P2, error_px: f32, c: Rgba) {
    f.circle_lines(p, error_px.max(H * 1.4), Rgba(c.0, c.1, c.2, c.3 / 2));
    let r = H * 0.9;
    let pts = [[p[0], p[1] - r], [p[0] + r, p[1]], [p[0], p[1] + r], [p[0] - r, p[1]]];
    for k in 0..4 {
        // Each edge in two dashes.
        let (a, b) = (pts[k], pts[(k + 1) % 4]);
        let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        f.line(at(0.0), at(0.4), 2.0, c);
        f.line(at(0.6), at(1.0), 2.0, c);
    }
    f.circle(p, 3.5, c);
}

/// Destroyed: a cross over the symbol.
pub fn destroyed(f: &mut Frame, p: P2, c: Rgba) {
    let r = H * 0.9;
    f.line([p[0] - r, p[1] - r], [p[0] + r, p[1] + r], 2.0, c);
    f.line([p[0] - r, p[1] + r], [p[0] + r, p[1] - r], 2.0, c);
}

/// Damaged (mobility or firepower kill): a single slash.
pub fn damaged(f: &mut Frame, p: P2, c: Rgba) {
    let r = H * 0.9;
    f.line([p[0] - r, p[1] + r], [p[0] + r, p[1] - r], 2.0, c);
}

/// Platoon echelon amplifier: three dots above the frame.
pub fn echelon_platoon(f: &mut Frame, p: P2, c: Rgba) {
    for k in -1..=1 {
        f.circle([p[0] + k as f32 * 5.0, p[1] - H / 2.0 - 5.0], 1.6, c);
    }
}

fn dashed(f: &mut Frame, a: P2, b: P2, c: Rgba) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt();
    let n = (len / 6.0).max(1.0) as usize;
    for k in (0..n).step_by(2) {
        let (t0, t1) = (k as f32 / n as f32, ((k + 1) as f32 / n as f32).min(1.0));
        f.line([a[0] + dx * t0, a[1] + dy * t0], [a[0] + dx * t1, a[1] + dy * t1], 1.5, c);
    }
}

/// Battle position graphic: circle, orientation arrow towards the threat, label.
/// Dashed while planned (not yet acknowledged), solid once executing.
pub fn battle_position(
    f: &mut Frame,
    cam: &Camera,
    centre: [f64; 2],
    radius: f64,
    facing: f64,
    label: &str,
    solid: bool,
) {
    let c = style::FRIENDLY;
    let n = 48;
    let pts: Vec<P2> = (0..=n)
        .map(|k| {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            cam.to_screen([centre[0] + radius * a.sin(), centre[1] + radius * a.cos()])
        })
        .collect();
    for w in pts.windows(2) {
        if solid {
            f.line(w[0], w[1], 1.5, c);
        } else {
            dashed(f, w[0], w[1], c);
        }
    }
    let tip = [centre[0] + facing.sin() * radius * 1.6, centre[1] + facing.cos() * radius * 1.6];
    let (a, b) = (cam.to_screen(centre), cam.to_screen(tip));
    f.line(a, b, 1.5, c);
    let back = facing + std::f64::consts::PI;
    for d in [-0.4f64, 0.4] {
        let q = [tip[0] + (back + d).sin() * radius * 0.25, tip[1] + (back + d).cos() * radius * 0.25];
        f.line(b, cam.to_screen(q), 1.5, c);
    }
    f.text(label, a[0] + 6.0, a[1] + 6.0, style::FONT, c);
}

/// Supply point (MIL-STD-2525D / APP-6D sustainment control-measure point, simplified): a pin
/// frame whose apex marks the location, "SP" inside, the callsign to the right and, when zoomed
/// in far enough to matter, the dashed circle a vehicle must be inside to be served. `c` is the
/// affiliation colour (friendly).
/// The maintenance collection point (TODO C6): a pinned box marked UMCP, as the supply point.
pub fn collection_point(f: &mut Frame, cam: &Camera, pos: [f64; 2], c: Rgba) {
    let p = cam.to_screen(pos);
    let tw = f.text_width("UMCP", style::FONT);
    let (w, h, tip) = (tw + 10.0, 15.0, 9.0);
    let (x0, x1, y1) = (p[0] - w / 2.0, p[0] + w / 2.0, p[1] - tip);
    let y0 = y1 - h;
    f.rect(x0, y0, w, h, Rgba(10, 18, 24, 200));
    let outline = [[x0, y0], [x1, y0], [x1, y1], [p[0], p[1]], [x0, y1]];
    for k in 0..outline.len() {
        f.line(outline[k], outline[(k + 1) % outline.len()], 1.5, c);
    }
    f.text("UMCP", p[0] - tw / 2.0, y0 + 3.0, style::FONT, c);
}

pub fn supply_point(f: &mut Frame, cam: &Camera, pos: [f64; 2], radius_m: f64, label: &str, c: Rgba) {
    let p = cam.to_screen(pos);
    let r = (radius_m / cam.mpp) as f32;
    if r > 10.0 {
        let n = 32;
        let pts: Vec<P2> = (0..=n)
            .map(|k| {
                let a = k as f64 / n as f64 * std::f64::consts::TAU;
                cam.to_screen([pos[0] + radius_m * a.sin(), pos[1] + radius_m * a.cos()])
            })
            .collect();
        for w in pts.windows(2).step_by(2) {
            f.line(w[0], w[1], 1.0, c);
        }
    }
    let (w, h, tip) = (24.0, 15.0, 9.0);
    let (x0, x1, y1) = (p[0] - w / 2.0, p[0] + w / 2.0, p[1] - tip);
    let y0 = y1 - h;
    f.rect(x0, y0, w, h, Rgba(10, 18, 24, 200));
    let outline = [[x0, y0], [x1, y0], [x1, y1], [p[0], p[1]], [x0, y1]];
    for k in 0..outline.len() {
        f.line(outline[k], outline[(k + 1) % outline.len()], 1.5, c);
    }
    let tw = f.text_width("SP", style::FONT);
    f.text("SP", p[0] - tw / 2.0, y0 + 3.0, style::FONT, c);
    f.text(label, x1 + 4.0, y0 + 3.0, style::FONT, c);
}

/// Hull footprint at true scale (drawn when zoomed in) with the gun line along the turret.
#[allow(clippy::too_many_arguments)]
pub fn hull(f: &mut Frame, cam: &Camera, pos: [f64; 2], heading: f64, turret: f64, length: f64, width: f64, c: Rgba) {
    let (s, co) = (heading.sin(), heading.cos());
    let fwd = [s, co];
    let right = [co, -s];
    let corner =
        |a: f64, b: f64| cam.to_screen([pos[0] + fwd[0] * a + right[0] * b, pos[1] + fwd[1] * a + right[1] * b]);
    let (hl, hw) = (length / 2.0, width / 2.0);
    let q = [corner(hl, -hw), corner(hl, hw), corner(-hl, hw), corner(-hl, -hw)];
    for k in 0..4 {
        f.line(q[k], q[(k + 1) % 4], 1.5, c);
    }
    let gun = [pos[0] + turret.sin() * length * 1.05, pos[1] + turret.cos() * length * 1.05];
    f.line(cam.to_screen(pos), cam.to_screen(gun), 1.5, c);
}

pub fn selection(f: &mut Frame, p: P2) {
    let (x0, y0, x1, y1) = (p[0] - W / 2.0 - 4.0, p[1] - H / 2.0 - 4.0, p[0] + W / 2.0 + 4.0, p[1] + H / 2.0 + 4.0);
    let l = 6.0;
    let c = style::SELECT;
    for (cx, cy, dx, dy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x0, y1, 1.0, -1.0), (x1, y1, -1.0, -1.0)] {
        f.line([cx, cy], [cx + dx * l, cy], 1.5, c);
        f.line([cx, cy], [cx, cy + dy * l], 1.5, c);
    }
}

/// Control-measure graphics (MIL-STD-2525D tactical graphics, simplified).
pub fn graphic(f: &mut Frame, cam: &Camera, g: &sim::view::Graphic, highlight: bool) {
    use sim::view::GraphicKind;
    let c = if highlight { style::SELECT } else { Rgba(200, 200, 200, 230) };
    match &g.kind {
        GraphicKind::PhaseLine { points } => {
            let pts: Vec<P2> = points.iter().map(|&p| cam.to_screen(p)).collect();
            for w in pts.windows(2) {
                f.line(w[0], w[1], 2.0, c);
            }
            for p in [pts.first(), pts.last()].into_iter().flatten() {
                f.text(&g.label, p[0] + 4.0, p[1] - 14.0, style::FONT, c);
            }
        }
        GraphicKind::Objective { centre, radius } => {
            let n = 40;
            let pts: Vec<P2> = (0..=n)
                .map(|k| {
                    let a = k as f64 / n as f64 * std::f64::consts::TAU;
                    cam.to_screen([centre[0] + radius * a.sin(), centre[1] + radius * a.cos()])
                })
                .collect();
            for w in pts.windows(2) {
                f.line(w[0], w[1], 2.0, c);
            }
            let p = cam.to_screen(*centre);
            f.text(&g.label, p[0] - 16.0, p[1] - 5.0, style::FONT_L - 8, c);
        }
        GraphicKind::Trp { at } => {
            let p = cam.to_screen(*at);
            f.circle_lines(p, 6.0, c);
            f.line([p[0] - 8.0, p[1]], [p[0] + 8.0, p[1]], 1.0, c);
            f.line([p[0], p[1] - 8.0], [p[0], p[1] + 8.0], 1.0, c);
            f.text(&g.label, p[0] + 9.0, p[1] + 2.0, style::FONT, c);
        }
        GraphicKind::BattlePosition { centre, radius, facing } => {
            battle_position(f, cam, *centre, *radius, *facing, &g.label, true)
        }
    }
}

/// An obstacle (M8d; APP-6D obstacle graphics, simplified): the line with marks by kind (ditch:
/// teeth on the enemy side; wire: crosses; abatis: Vs; dragon's teeth: triangles), a minefield as
/// its band with mine circles, lanes as two edges, and the kind written beside it (colour is
/// never the only cue).
pub fn obstacle(f: &mut Frame, cam: &Camera, o: &sim::view::ObstacleView, c: Rgba) {
    let pts: Vec<P2> = o.points.iter().map(|p| cam.to_screen(*p)).collect();
    let thin = Rgba(c.0, c.1, c.2, 200);
    let half = o.width_m / 2.0;
    // Mark spacing along the line, in metres, so marks are about 14 px apart.
    let every = (14.0 * cam.mpp).max(2.0);
    let mut marks: Vec<([f64; 2], [f64; 2])> = Vec::new(); // (point, unit normal)
    for w in o.points.windows(2) {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let l = (dx * dx + dy * dy).sqrt();
        if l < 1e-6 {
            continue;
        }
        let (tx, ty) = (dx / l, dy / l);
        let n = [-ty, tx];
        let k = (l / every).floor() as usize;
        for i in 0..k {
            let s = (i as f64 + 0.5) * every;
            marks.push(([w[0][0] + tx * s, w[0][1] + ty * s], n));
        }
        if matches!(o.kind.as_str(), "minefield" | "scatterable") {
            let edge = |sgn: f64| {
                [
                    cam.to_screen([w[0][0] + n[0] * half * sgn, w[0][1] + n[1] * half * sgn]),
                    cam.to_screen([w[1][0] + n[0] * half * sgn, w[1][1] + n[1] * half * sgn]),
                ]
            };
            for e in [edge(1.0), edge(-1.0)] {
                dashed(f, e[0], e[1], thin);
            }
            for p in [w[0], w[1]] {
                let a = cam.to_screen([p[0] + n[0] * half, p[1] + n[1] * half]);
                let b = cam.to_screen([p[0] - n[0] * half, p[1] - n[1] * half]);
                dashed(f, a, b, thin);
            }
        }
    }
    if !matches!(o.kind.as_str(), "minefield" | "scatterable") {
        for w in pts.windows(2) {
            f.line(w[0], w[1], 1.5, c);
        }
    }
    let m = 4.0 * cam.mpp; // a 4 px mark, in metres
    for (p, n) in &marks {
        let t = [n[1], -n[0]];
        let at = |a: f64, b: f64| cam.to_screen([p[0] + n[0] * a + t[0] * b, p[1] + n[1] * a + t[1] * b]);
        match o.kind.as_str() {
            "ditch" => {
                f.line(at(0.0, -m), at(m * 1.5, 0.0), 1.0, c);
                f.line(at(m * 1.5, 0.0), at(0.0, m), 1.0, c);
            }
            "wire" => {
                f.line(at(-m, -m), at(m, m), 1.0, c);
                f.line(at(-m, m), at(m, -m), 1.0, c);
            }
            "abatis" => {
                f.line(at(m * 1.5, -m), at(0.0, 0.0), 1.0, c);
                f.line(at(0.0, 0.0), at(m * 1.5, m), 1.0, c);
            }
            "teeth" => {
                f.line(at(-m, -m), at(m, 0.0), 1.0, c);
                f.line(at(m, 0.0), at(-m, m), 1.0, c);
                f.line(at(-m, m), at(-m, -m), 1.0, c);
            }
            _ => {
                let r = (m / cam.mpp * 0.6) as f32;
                f.circle_lines(cam.to_screen(*p), r.max(2.0), c);
            }
        }
    }
    for l in &o.lanes {
        let (dx, dy) = (l.b[0] - l.a[0], l.b[1] - l.a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        // At least 3 px apart, so a lane reads when zoomed out.
        let h = (l.width_m / 2.0).max(1.5 * cam.mpp);
        let n = [-dy / len * h, dx / len * h];
        let lane = Rgba(225, 215, 160, 230);
        for s in [1.0, -1.0] {
            let a = cam.to_screen([l.a[0] + n[0] * s, l.a[1] + n[1] * s]);
            let b = cam.to_screen([l.b[0] + n[0] * s, l.b[1] + n[1] * s]);
            if l.open { dashed(f, a, b, lane) } else { f.line(a, b, 1.5, lane) }
        }
        let mid = cam.to_screen([(l.a[0] + l.b[0]) / 2.0, (l.a[1] + l.b[1]) / 2.0]);
        let label = if l.open { "LANE (CUTTING)" } else { "LANE" };
        f.text(label, mid[0] + 6.0, mid[1] + 4.0, style::FONT_S, lane);
    }
    let mid = pts[pts.len() / 2];
    let name = match o.kind.as_str() {
        "ditch" => "AT DITCH",
        "minefield" => "MINES",
        "scatterable" => "MINES (SCATTERED)",
        "teeth" => "TEETH",
        _ => o.name.as_str(),
    };
    f.text(name, mid[0] + 6.0, mid[1] - 14.0, style::FONT_S, c);
}
