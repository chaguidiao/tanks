//! Stage 7 — validation (TERRAIN.md §3): automatic checks on a baked map, for generated,
//! imported and hand-edited maps alike. Each check gives a finding with a measured value; a
//! failed check is a warning for the author, not an error (an imported valley may hold a
//! closed basin, an authored map may want a dead end).
//!
//! Checks: rivers flow downhill to an edge, a lake or another river; every road crossing of a
//! river has a bridge or a ford; road grades stay drivable; every settlement is reachable over
//! ground from the map edge; every edge has usable entry ground; relief offers hull-down
//! positions (TERRAIN.md §6.3).

use std::collections::VecDeque;

use terrain::features::RoadClass;
use terrain::{AuthoringPackage, BakedMap, Grid};

/// One check's outcome.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub check: &'static str,
    pub ok: bool,
    /// What was measured, in plain words with numbers.
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.findings.iter().all(|f| f.ok)
    }

    pub fn failed(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|f| !f.ok)
    }

    fn push(&mut self, check: &'static str, ok: bool, detail: String) {
        self.findings.push(Finding { check, ok, detail });
    }
}

/// Steepest grade a road of the class may keep over 40 m after the bake (rise/run). Basis: German
/// road design (RAS-L) aims at 4–8 % for main roads, with 10–12 % accepted in hill country;
/// minor roads reach about 15 %, farm tracks 15–20 %. Generator acceptance limits (estimates),
/// not sim data.
fn max_grade(c: RoadClass) -> f64 {
    match c {
        RoadClass::Main => 0.12,
        RoadClass::Secondary | RoadClass::Street => 0.15,
        RoadClass::Track => 0.22,
    }
}

/// Share of an edge's cells a heavy vehicle can enter for the edge to count as usable.
const EDGE_MIN_SHARE: f64 = 0.25;
/// Minimum share of 100 m squares with at least a hull-down height (2.4 m) of local relief.
const HULL_DOWN_MIN_SHARE: f64 = 0.10;

/// Run every check. `class` names the mobility class used for ground checks (heaviest vehicle
/// by default: the one most likely to be stuck).
pub fn check(pkg: &AuthoringPackage, baked: &BakedMap, class: Option<&str>) -> Report {
    let mut r = Report::default();
    rivers(pkg, baked, &mut r);
    crossings(pkg, baked, &mut r);
    grades(pkg, baked, &mut r);
    let layer = match class {
        Some(c) => baked.mobility(c),
        None => baked
            .mobility
            .iter()
            .filter(|m| !m.class.foot)
            .max_by(|a, b| a.class.mass_kg.total_cmp(&b.class.mass_kg).then(b.class.id.cmp(&a.class.id))),
    };
    if let Some(l) = layer {
        let speed: &Grid<u8> = &l.speed;
        reach(pkg, baked, speed, &l.class.id, &mut r);
        edges(speed, &l.class.id, &mut r);
    }
    hull_down(baked, &mut r);
    r
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn rivers(pkg: &AuthoringPackage, b: &BakedMap, r: &mut Report) {
    let (wm, hm) = (b.manifest.width_m(), b.manifest.height_m());
    let cell = b.manifest.cell_size_m;
    let feats = &pkg.features;
    let mut bad = Vec::new();
    for rv in &feats.rivers {
        let (Some(&first), Some(&last)) = (rv.points.first(), rv.points.last()) else { continue };
        let e = 8.0 * cell;
        let at_edge = |p: [f64; 2]| p[0] < e || p[1] < e || p[0] > wm - e || p[1] > hm - e;
        let joins = feats.rivers.iter().any(|o| {
            o.id != rv.id && o.points.windows(2).any(|s| terrain::raster::seg_dist(last, s[0], s[1]) < 3.0 * cell)
        });
        let in_lake = feats.lakes.iter().any(|l| inside(&l.ring, last));
        // The baked water surface may not rise downstream (more than quantisation).
        let surf = |p: [f64; 2]| {
            let (i, j) = b.elevation.cell_of(p[0], p[1]);
            b.elevation.z.get(i, j) as f64 + b.water_depth.get(i, j) as f64
        };
        let rises = surf(last) > surf(first) + 0.5;
        if !(at_edge(last) || joins || in_lake) || rises {
            bad.push(rv.id);
        }
    }
    let n = feats.rivers.len();
    r.push(
        "rivers flow to an edge, a lake or a river",
        bad.is_empty(),
        format!(
            "{} of {n} rivers fail{}",
            bad.len(),
            if bad.is_empty() { String::new() } else { format!(" (ids {bad:?})") }
        ),
    );
}

fn crossings(pkg: &AuthoringPackage, b: &BakedMap, r: &mut Report) {
    let feats = &pkg.features;
    let w = b.water_depth.w;
    let mut total = 0;
    let mut wet = Vec::new();
    for road in &feats.roads {
        for s in road.points.windows(2) {
            for rv in &feats.rivers {
                for t in rv.points.windows(2) {
                    let Some(p) = crate::rivers::segment_cross(s[0], s[1], t[0], t[1]) else { continue };
                    total += 1;
                    let (i, j) = b.elevation.cell_of(p[0], p[1]);
                    let k = (j * w + i) as u32;
                    let bridged =
                        b.bridges.iter().any(|x| x.cells.contains(&k)) || b.water_depth.data[k as usize] <= 0.0;
                    let forded = feats.fords.iter().any(|f| dist(f.at, p) < 30.0);
                    if !(bridged || forded) {
                        wet.push([p[0].round(), p[1].round()]);
                    }
                }
            }
        }
    }
    r.push(
        "road crossings of rivers have a bridge or ford",
        wet.is_empty(),
        format!(
            "{} of {total} crossings open water{}",
            wet.len(),
            if wet.is_empty() { String::new() } else { format!(" at {wet:?}") }
        ),
    );
}

fn grades(pkg: &AuthoringPackage, b: &BakedMap, r: &mut Report) {
    const STEP: f64 = 40.0;
    let mut worst: Option<(f64, u32, RoadClass)> = None;
    let mut bad = 0;
    for road in &pkg.features.roads {
        let pts = resample(&road.points, STEP);
        let lim = max_grade(road.props.class);
        let mut over = false;
        for s in pts.windows(2) {
            let g = (b.elevation.height(s[1][0], s[1][1]) - b.elevation.height(s[0][0], s[0][1])).abs() / STEP;
            if g > lim {
                over = true;
            }
            if worst.is_none_or(|w| g / lim > w.0 / max_grade(w.2)) {
                worst = Some((g, road.id, road.props.class));
            }
        }
        bad += over as usize;
    }
    let detail = match worst {
        Some((g, id, c)) => format!(
            "{bad} of {} roads exceed their class limit; steepest {:.0} % (road {id}, {c:?}, limit {:.0} %)",
            pkg.features.roads.len(),
            g * 100.0,
            max_grade(c) * 100.0
        ),
        None => "no roads".into(),
    };
    r.push("road grades", bad == 0, detail);
}

/// Points every `step` m along a polyline (the last point included).
fn resample(p: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let mut carry = 0.0;
    for s in p.windows(2) {
        let l = dist(s[0], s[1]);
        let mut t = carry;
        while t < l {
            let f = t / l;
            out.push([s[0][0] + (s[1][0] - s[0][0]) * f, s[0][1] + (s[1][1] - s[0][1]) * f]);
            t += step;
        }
        carry = t - l;
    }
    if let Some(&q) = p.last() {
        out.push(q);
    }
    out
}

fn inside(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    let n = ring.len();
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
    }
    c
}

/// Cells reachable over passable ground from any passable edge cell (4-connected flood).
fn reachable(speed: &Grid<u8>) -> Vec<bool> {
    let (w, h) = (speed.w, speed.h);
    let mut seen = vec![false; w * h];
    let mut q = VecDeque::new();
    for j in 0..h {
        for i in 0..w {
            if (i == 0 || j == 0 || i == w - 1 || j == h - 1) && speed.get(i, j) > 0 {
                seen[j * w + i] = true;
                q.push_back(j * w + i);
            }
        }
    }
    while let Some(k) = q.pop_front() {
        let (i, j) = (k % w, k / w);
        let nb = [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)];
        for (a, c) in nb {
            if a < w && c < h {
                let n = c * w + a;
                if !seen[n] && speed.data[n] > 0 {
                    seen[n] = true;
                    q.push_back(n);
                }
            }
        }
    }
    seen
}

/// Settlements: clusters of buildings within 150 m of each other. Each must have reachable
/// ground within 60 m of its centre.
fn reach(pkg: &AuthoringPackage, b: &BakedMap, speed: &Grid<u8>, class: &str, r: &mut Report) {
    let centres: Vec<[f64; 2]> = pkg
        .features
        .buildings
        .iter()
        .filter_map(|x| {
            let n = x.ring.len() as f64;
            (n > 0.0)
                .then(|| [x.ring.iter().map(|p| p[0]).sum::<f64>() / n, x.ring.iter().map(|p| p[1]).sum::<f64>() / n])
        })
        .collect();
    // Single-link clustering (sorted input, deterministic).
    let mut label = vec![usize::MAX; centres.len()];
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for s in 0..centres.len() {
        if label[s] != usize::MAX {
            continue;
        }
        let id = clusters.len();
        let mut stack = vec![s];
        label[s] = id;
        let mut members = Vec::new();
        while let Some(a) = stack.pop() {
            members.push(a);
            for (k, c) in centres.iter().enumerate() {
                if label[k] == usize::MAX && dist(*c, centres[a]) < 150.0 {
                    label[k] = id;
                    stack.push(k);
                }
            }
        }
        clusters.push(members);
    }
    let seen = reachable(speed);
    let w = speed.w;
    let cell = b.manifest.cell_size_m;
    let rad = (60.0 / cell).ceil() as i64;
    let mut cut = Vec::new();
    let settlements: Vec<&Vec<usize>> = clusters.iter().filter(|c| c.len() >= 3).collect();
    for c in &settlements {
        let n = c.len() as f64;
        let ctr =
            [c.iter().map(|&k| centres[k][0]).sum::<f64>() / n, c.iter().map(|&k| centres[k][1]).sum::<f64>() / n];
        let (ci, cj) = b.elevation.cell_of(ctr[0], ctr[1]);
        let mut ok = false;
        'o: for dj in -rad..=rad {
            for di in -rad..=rad {
                let (i, j) = (ci as i64 + di, cj as i64 + dj);
                if i >= 0 && j >= 0 && (i as usize) < w && (j as usize) < speed.h && seen[j as usize * w + i as usize] {
                    ok = true;
                    break 'o;
                }
            }
        }
        if !ok {
            cut.push([ctr[0].round(), ctr[1].round()]);
        }
    }
    r.push(
        "settlements reachable from the map edge",
        cut.is_empty(),
        format!(
            "{} of {} settlements cut off for class {class}{}",
            cut.len(),
            settlements.len(),
            if cut.is_empty() { String::new() } else { format!(" at {cut:?}") }
        ),
    );
}

fn edges(speed: &Grid<u8>, class: &str, r: &mut Report) {
    let (w, h) = (speed.w, speed.h);
    let share = |cells: &mut dyn Iterator<Item = (usize, usize)>| {
        let (mut n, mut ok) = (0usize, 0usize);
        for (i, j) in cells {
            n += 1;
            ok += (speed.get(i, j) > 0) as usize;
        }
        ok as f64 / n.max(1) as f64
    };
    let s = [
        ("S", share(&mut (0..w).map(|i| (i, 0)))),
        ("N", share(&mut (0..w).map(|i| (i, h - 1)))),
        ("W", share(&mut (0..h).map(|j| (0, j)))),
        ("E", share(&mut (0..h).map(|j| (w - 1, j)))),
    ];
    let ok = s.iter().all(|e| e.1 >= EDGE_MIN_SHARE);
    let detail = s.iter().map(|(n, v)| format!("{n} {:.0} %", v * 100.0)).collect::<Vec<_>>().join(", ");
    r.push("map edges usable as entry zones", ok, format!("passable edge share for {class}: {detail}"));
}

/// Hull-down candidate density (TERRAIN.md §6.3): share of 100 m squares whose ground (baked
/// heights, no micro-relief) varies by at least 2.4 m, about a tank's hull height, so a crest or
/// fold can hide the hull. Water squares do not count.
fn hull_down(b: &BakedMap, r: &mut Report) {
    let cell = b.manifest.cell_size_m;
    let n = ((100.0 / cell).round() as usize).max(2);
    let (w, h) = (b.elevation.z.w, b.elevation.z.h);
    let (mut tot, mut hit) = (0usize, 0usize);
    for bj in (0..h.saturating_sub(n)).step_by(n) {
        for bi in (0..w.saturating_sub(n)).step_by(n) {
            let (mut lo, mut hi, mut dry) = (f32::INFINITY, f32::NEG_INFINITY, true);
            for j in bj..bj + n {
                for i in bi..bi + n {
                    let z = b.elevation.z.get(i, j);
                    lo = lo.min(z);
                    hi = hi.max(z);
                    dry &= b.water_depth.get(i, j) <= 0.0;
                }
            }
            if dry {
                tot += 1;
                hit += (hi - lo >= 2.4) as usize;
            }
        }
    }
    let share = hit as f64 / tot.max(1) as f64;
    r.push(
        "hull-down relief",
        share >= HULL_DOWN_MIN_SHARE,
        format!(
            "{:.0} % of dry 100 m squares have 2.4 m of relief (minimum {:.0} %)",
            share * 100.0,
            HULL_DOWN_MIN_SHARE * 100.0
        ),
    );
}
