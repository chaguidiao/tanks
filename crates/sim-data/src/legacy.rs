//! Vehicle ids from before the real designations (DESIGN.md §14 #43, 2026-12-06).
//!
//! Scenarios, saved workshop configurations and quick-battle setups written by players before
//! the rename name vehicles by their old fictional ids. Loading maps them to the current ids so
//! those files keep working; files in `data/` already use the new ids.

use crate::{BattleParams, ScenarioDef, VehicleConfig};

/// Old id, current id.
const RENAMED: [(&str, &str); 21] = [
    ("bulwark_a0", "m1"),
    ("bulwark_a1", "m1a1"),
    ("bulwark_a2", "m1a2_sep"),
    ("kurgan_a", "t72a"),
    ("kurgan_b", "t72b"),
    ("kurgan_c", "t90a"),
    ("kholm_b", "t64b"),
    ("uval_b", "t80b"),
    ("skif_m0", "bmp1"),
    ("skif_m1", "bmp2"),
    ("ward_m2", "m2_bradley"),
    ("ward_m3", "m3_bradley"),
    ("falcon_r1", "scimitar"),
    ("korsak_r2", "brdm2"),
    ("filin_r3", "brm3k"),
    ("hawser_a1", "m88a1"),
    ("buksir", "brem1"),
    ("carter_c", "m977"),
    ("carter_f", "m978"),
    ("volok_c", "ural4320"),
    ("volok_f", "atz5"),
];

/// The current id for `id`, which may be a configured vehicle `<base>~<config>`.
pub fn current_vehicle_id(id: &str) -> String {
    let (base, rest) = match id.split_once(crate::CONFIG_SEP) {
        Some((b, r)) => (b, Some(r)),
        None => (id, None),
    };
    let base = RENAMED.iter().find(|(old, _)| *old == base).map_or(base, |(_, new)| new);
    match rest {
        Some(r) => format!("{base}{}{r}", crate::CONFIG_SEP),
        None => base.to_owned(),
    }
}

fn fix(id: &mut String) {
    let new = current_vehicle_id(id);
    if new != *id {
        *id = new;
    }
}

pub fn upgrade_config(c: &mut VehicleConfig) {
    fix(&mut c.base);
}

pub fn upgrade_scenario(def: &mut ScenarioDef) {
    for side in &mut def.sides {
        for u in &mut side.units {
            fix(&mut u.vehicle);
        }
    }
    def.configs.iter_mut().for_each(upgrade_config);
}

pub fn upgrade_battle(p: &mut BattleParams) {
    for f in [&mut p.player, &mut p.enemy] {
        for pick in &mut f.platoons {
            pick.vehicle.iter_mut().for_each(fix);
        }
        if let Some(a) = &mut f.auto {
            a.tank.iter_mut().for_each(fix);
            a.mech.iter_mut().for_each(fix);
        }
    }
    p.configs.iter_mut().for_each(upgrade_config);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_ids_map_to_real_designations() {
        assert_eq!(current_vehicle_id("bulwark_a1"), "m1a1");
        assert_eq!(current_vehicle_id("kurgan_b~K5"), "t72b~K5");
        assert_eq!(current_vehicle_id("m1a1"), "m1a1");
        assert_eq!(current_vehicle_id("unknown"), "unknown");
    }

    #[test]
    fn every_current_id_exists() {
        let ds = crate::DataSet::load(&crate::find_data_dir().unwrap()).unwrap();
        for (_, new) in RENAMED {
            assert!(ds.vehicle(new).is_some(), "{new}");
        }
    }
}
