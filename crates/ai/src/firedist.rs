//! Platoon fire distribution (ATP 3-20.15 (2025) ch. 4, fire distribution and control): the
//! fire patterns. *Frontal*: tanks engage targets on their own side of the formation so that fires
//! spread across the enemy instead of massing on the nearest target. *Depth*: targets strung out
//! in depth along the line of fire are taken near and far at once, so the platoon does not walk its
//! fire from the front of a column to the back. *Cross*: a tank that cannot see its frontal target
//! (obstruction, smoke) takes the one on the opposite side instead (`cross_of`).

use crate::picture::Vec2;

/// Returns, for each shooter, the index of its target. Shooters and targets are ordered
/// left-to-right across the axis from the shooters' centroid to the targets' centroid and
/// paired in order (every target covered when shooters ≥ targets).
pub fn frontal(shooters: &[Vec2], targets: &[Vec2]) -> Vec<usize> {
    if shooters.is_empty() || targets.is_empty() {
        return Vec::new();
    }
    let c = |v: &[Vec2]| {
        let n = v.len() as f64;
        [v.iter().map(|p| p[0]).sum::<f64>() / n, v.iter().map(|p| p[1]).sum::<f64>() / n]
    };
    let (cs, ct) = (c(shooters), c(targets));
    let axis = crate::drive::bearing(cs, ct);
    let right = [libm::cos(axis), -libm::sin(axis)];
    let lateral = |p: &Vec2| p[0] * right[0] + p[1] * right[1];
    let mut si: Vec<usize> = (0..shooters.len()).collect();
    si.sort_by(|&a, &b| lateral(&shooters[a]).total_cmp(&lateral(&shooters[b])).then(a.cmp(&b)));
    let mut ti: Vec<usize> = (0..targets.len()).collect();
    ti.sort_by(|&a, &b| lateral(&targets[a]).total_cmp(&lateral(&targets[b])).then(a.cmp(&b)));
    let mut out = vec![0; shooters.len()];
    let (ns, nt) = (shooters.len(), targets.len());
    for (rank, &s) in si.iter().enumerate() {
        let t = if ns == 1 { 0 } else { (rank * (nt - 1) + (ns - 1) / 2) / (ns - 1).max(1) };
        out[s] = ti[t.min(nt - 1)];
    }
    out
}

/// Which pattern the targets call for: depth when they are spread along the line of fire more
/// than twice as much as across it, otherwise frontal.
pub fn in_depth(shooters: &[Vec2], targets: &[Vec2]) -> bool {
    if targets.len() < 2 || shooters.is_empty() {
        return false;
    }
    let c = |v: &[Vec2]| {
        let n = v.len() as f64;
        [v.iter().map(|p| p[0]).sum::<f64>() / n, v.iter().map(|p| p[1]).sum::<f64>() / n]
    };
    let (cs, ct) = (c(shooters), c(targets));
    let axis = crate::drive::bearing(cs, ct);
    let (fwd, right) = ([libm::sin(axis), libm::cos(axis)], [libm::cos(axis), -libm::sin(axis)]);
    let spread = |d: [f64; 2]| {
        let v: Vec<f64> = targets.iter().map(|p| p[0] * d[0] + p[1] * d[1]).collect();
        v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - v.iter().copied().fold(f64::INFINITY, f64::min)
    };
    spread(fwd) > 2.0 * spread(right).max(50.0)
}

/// Depth pattern: targets ordered near to far, shooters (ordered across the axis) take them
/// alternately from the near and the far end, so both ends of the column are under fire at once.
pub fn depth(shooters: &[Vec2], targets: &[Vec2]) -> Vec<usize> {
    if shooters.is_empty() || targets.is_empty() {
        return Vec::new();
    }
    let n = shooters.len() as f64;
    let cs = [shooters.iter().map(|p| p[0]).sum::<f64>() / n, shooters.iter().map(|p| p[1]).sum::<f64>() / n];
    let mut ti: Vec<usize> = (0..targets.len()).collect();
    let r = |i: usize| libm::hypot(targets[i][0] - cs[0], targets[i][1] - cs[1]);
    ti.sort_by(|&a, &b| r(a).total_cmp(&r(b)).then(a.cmp(&b)));
    let order: Vec<usize> =
        (0..ti.len()).map(|k| if k % 2 == 0 { ti[k / 2] } else { ti[ti.len() - 1 - k / 2] }).collect();
    (0..shooters.len()).map(|k| order[k % order.len()]).collect()
}

/// The pattern the geometry calls for (frontal or depth).
pub fn distribute(shooters: &[Vec2], targets: &[Vec2]) -> Vec<usize> {
    if in_depth(shooters, targets) { depth(shooters, targets) } else { frontal(shooters, targets) }
}

/// Cross pattern for one tank: the target mirrored across the platoon's frontage from its frontal
/// one (ATP 3-20.15 ch. 4: used when obstructions keep tanks from firing to their front).
pub fn cross_of(shooters: &[Vec2], targets: &[Vec2], frontal_target: usize) -> usize {
    if targets.len() < 2 || shooters.is_empty() {
        return frontal_target;
    }
    let n = shooters.len() as f64;
    let cs = [shooters.iter().map(|p| p[0]).sum::<f64>() / n, shooters.iter().map(|p| p[1]).sum::<f64>() / n];
    let m = targets.len() as f64;
    let ct = [targets.iter().map(|p| p[0]).sum::<f64>() / m, targets.iter().map(|p| p[1]).sum::<f64>() / m];
    let axis = crate::drive::bearing(cs, ct);
    let right = [libm::cos(axis), -libm::sin(axis)];
    let lateral = |p: &Vec2| (p[0] - ct[0]) * right[0] + (p[1] - ct[1]) * right[1];
    let want = -lateral(&targets[frontal_target]);
    (0..targets.len())
        .filter(|&i| i != frontal_target)
        .min_by(|&a, &b| (lateral(&targets[a]) - want).abs().total_cmp(&(lateral(&targets[b]) - want).abs()))
        .unwrap_or(frontal_target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flank_tanks_take_flank_targets() {
        // Shooters in a line facing north; targets spread west to east.
        let shooters = [[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0]];
        let targets = [[350.0, 2000.0], [-50.0, 2000.0]];
        let a = frontal(&shooters, &targets);
        assert_eq!(a[0], 1, "westernmost tank takes the western target");
        assert_eq!(a[3], 0, "easternmost tank takes the eastern target");
        assert!(a.contains(&0) && a.contains(&1));
    }

    #[test]
    fn a_column_in_depth_is_taken_at_both_ends() {
        let shooters = [[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0]];
        // A column coming straight at the platoon, 1.5 to 2.4 km out.
        let targets = [[150.0, 1500.0], [160.0, 1800.0], [140.0, 2100.0], [150.0, 2400.0]];
        assert!(in_depth(&shooters, &targets));
        let a = distribute(&shooters, &targets);
        assert!(a.contains(&0) && a.contains(&3), "near and far ends both engaged: {a:?}");
        // Spread across the front: frontal.
        let line = [[-200.0, 2000.0], [100.0, 2000.0], [400.0, 2000.0]];
        assert!(!in_depth(&shooters, &line));
    }

    #[test]
    fn cross_fire_takes_the_target_on_the_other_side() {
        let shooters = [[0.0, 0.0], [300.0, 0.0]];
        let targets = [[-100.0, 2000.0], [400.0, 2000.0]];
        assert_eq!(cross_of(&shooters, &targets, 0), 1);
        assert_eq!(cross_of(&shooters, &targets, 1), 0);
    }
}
