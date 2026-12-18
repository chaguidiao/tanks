//! Forces for a generated battle: the player's picked platoons and the enemy's automatic force
//! (plan QB-QUICK-BATTLE-WORKSHOP §2.2), from each side's order of battle.

use sim_data::{AutoForce, BattleMission, DataSet, ForceParams, Mix, Orbat, PlatoonRole, PlatoonTemplate, Strength};

/// One platoon to place: its template, the vehicle that fills it and the squad it carries.
#[derive(Debug, Clone)]
pub struct PlatoonSpec {
    pub template: PlatoonTemplate,
    pub vehicle: String,
    pub squad: Option<String>,
}

impl PlatoonSpec {
    pub fn role(&self) -> PlatoonRole {
        self.template.role
    }
}

/// The base vehicle id of a vehicle or configured `<base>~<config>` id.
pub fn base_id(vehicle: &str) -> &str {
    vehicle.split('~').next().unwrap_or(vehicle)
}

/// The first preferred vehicle in service at `year`.
pub fn vehicle_for(t: &PlatoonTemplate, year: i32, ds: &DataSet) -> Option<String> {
    t.prefer.iter().find(|v| ds.vehicle(v).is_some_and(|d| d.in_service.contains(year))).cloned()
}

fn squad_for(t: &PlatoonTemplate, year: i32, ds: &DataSet) -> Option<String> {
    t.squad_types.iter().find(|q| ds.squad(q).is_some_and(|d| d.in_service.contains(year))).cloned()
}

/// The template filled for `year`, with `vehicle` if given.
pub fn spec(t: &PlatoonTemplate, vehicle: Option<&str>, year: i32, ds: &DataSet) -> Result<PlatoonSpec, String> {
    let vehicle = match vehicle {
        Some(v) => v.to_owned(),
        None => vehicle_for(t, year, ds).ok_or_else(|| format!("{}: NO VEHICLE IN SERVICE IN {year}", t.name))?,
    };
    // Squads ride only in carriers with seats (the template's vehicle may have been swapped).
    let seats = ds.vehicle(base_id(&vehicle)).and_then(|v| v.troops.as_ref()).is_some();
    let squad = if t.squads > 0 && seats { squad_for(t, year, ds) } else { None };
    Ok(PlatoonSpec { template: t.clone(), vehicle, squad })
}

/// The player's (or an explicit enemy's) platoons, in order.
/// The pack's engineer platoon at `year` (TODO D13e), if it has one in service.
pub fn engineer_platoon(orbat: &Orbat, year: i32, ds: &DataSet) -> Option<PlatoonSpec> {
    let t = orbat.template(&orbat.engineers.as_ref()?.template)?;
    spec(t, None, year, ds).ok()
}

pub fn picked(f: &ForceParams, orbat: &Orbat, year: i32, ds: &DataSet) -> Result<Vec<PlatoonSpec>, String> {
    f.platoons
        .iter()
        .map(|p| {
            let t = orbat.template(&p.template).ok_or_else(|| format!("UNKNOWN PLATOON TYPE {}", p.template))?;
            let mut s = spec(t, p.vehicle.as_deref(), year, ds)?;
            if let Some(n) = p.count {
                s.template.vehicles = s.template.vehicles.min(n.max(1) as u32);
            }
            Ok(s)
        })
        .collect()
}

/// Enemy-to-player ratio in fighting vehicles for the player's mission: the historical minimum
/// planning ratios of FM 3-90-1 (2013) (attack against a prepared defence 3:1, hasty attack
/// 2.5:1, defend 1:3; a meeting engagement taken as 1:1). These are planning factors for
/// arraying forces, not combat results (the Dupuy Institute's critique of the table), which is
/// what a generated battle needs: the batch shows what the ratio actually gives.
pub fn planning_ratio(mission: BattleMission) -> f64 {
    match mission {
        // The enemy defends a prepared position: the player needs 3:1.
        BattleMission::Attack => 1.0 / 3.0,
        // The enemy is a hasty screen the player attacks at about 2.5:1.
        BattleMission::ReconInForce => 1.0 / 2.5,
        // The enemy attacks the player's prepared defence at 3:1.
        BattleMission::Defend => 3.0,
        // A delay is fought against a stronger enemy (FM 3-90 ch. 12): 4:1.
        BattleMission::Delay => 4.0,
        // Two echelons, each about the 3:1 of a single attack less its losses: 4:1 in all.
        BattleMission::Waves => 4.0,
        BattleMission::Meeting => 1.0,
    }
}

/// The ratio after the strength setting.
pub fn ratio(mission: BattleMission, s: Strength) -> f64 {
    match s {
        Strength::Doctrinal => planning_ratio(mission),
        Strength::Weak => planning_ratio(mission) * 2.0 / 3.0,
        Strength::Strong => planning_ratio(mission) * 1.5,
        Strength::Even => 1.0,
    }
}

/// Most enemy platoons a generated battle fields (a battalion element).
pub const MAX_ENEMY_PLATOONS: usize = 9;

/// The enemy's automatic force: platoons of the mix's templates until the vehicle count reaches
/// the ratio times the player's, plus a recon element ahead of an attack with combined arms.
pub fn auto(
    a: &AutoForce,
    mission: BattleMission,
    player_vehicles: u32,
    orbat: &Orbat,
    year: i32,
    ds: &DataSet,
) -> Result<Vec<PlatoonSpec>, String> {
    let scale = a.scale_pct.unwrap_or(100) as f64 / 100.0;
    let target = (player_vehicles as f64 * ratio(mission, a.strength) * scale).round().max(1.0) as u32;
    let fill = |role: PlatoonRole| {
        let pick = match role {
            PlatoonRole::Tank => a.tank.as_deref(),
            PlatoonRole::Mech => a.mech.as_deref(),
            PlatoonRole::Recon => None,
        };
        orbat.of_role(role).and_then(|t| spec(t, pick, year, ds).ok())
    };
    let tank = fill(PlatoonRole::Tank);
    let mech = fill(PlatoonRole::Mech);
    let cycle: Vec<Option<PlatoonSpec>> = match a.mix {
        Mix::Tanks => vec![tank.clone()],
        Mix::Mech => vec![mech.clone(), tank.clone()],
        Mix::Combined => vec![tank.clone(), tank.clone(), mech.clone()],
    };
    // A template with nothing in service falls back to the other main role.
    let main: Vec<PlatoonSpec> =
        cycle.into_iter().filter_map(|c| c.or_else(|| tank.clone()).or_else(|| mech.clone())).collect();
    if main.is_empty() {
        return Err(format!("{}: NO TANK OR MECH PLATOON IN SERVICE IN {year}", orbat.side_name));
    }
    let mut out = Vec::new();
    let mut total = 0u32;
    while out.len() < MAX_ENEMY_PLATOONS {
        let next = &main[out.len() % main.len()];
        // Add a platoon while that brings the count nearer the target.
        let n = next.template.vehicles;
        if !out.is_empty() && total + n / 2 >= target {
            break;
        }
        total += n;
        out.push(next.clone());
    }
    let enemy_attacks = !mission.player_attacks();
    if enemy_attacks
        && a.mix == Mix::Combined
        && out.len() >= 2
        && let Some(r) = fill(PlatoonRole::Recon)
    {
        out.insert(0, r);
    }
    Ok(out)
}

/// Fighting vehicles in a force (the ratio counts these).
pub fn vehicles(f: &[PlatoonSpec]) -> u32 {
    f.iter().map(|p| p.template.vehicles).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ds() -> DataSet {
        DataSet::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")).unwrap()
    }

    /// FM 3-90-1 planning ratios: a defending player of 8 tanks meets 24 attacking vehicles
    /// (3:1), an attacking player of 12 meets 4 (1:3).
    #[test]
    fn auto_force_follows_the_planning_ratios() {
        let ds = ds();
        let red = ds.orbat("generic-opfor").unwrap();
        let tanks =
            AutoForce { strength: Strength::Doctrinal, mix: Mix::Tanks, tank: None, mech: None, scale_pct: None };
        let f = auto(&tanks, BattleMission::Defend, 8, red, 1987, &ds).unwrap();
        assert_eq!(vehicles(&f), 24, "eight three-tank platoons");
        assert!(f.iter().all(|p| p.vehicle == "t72b"), "the first preferred tank in service in 1987");
        let f = auto(&tanks, BattleMission::Attack, 12, red, 1987, &ds).unwrap();
        assert_eq!(vehicles(&f), 3, "one platoon of three for twelve: 1:4 rounds to the nearest platoon");
        let even = AutoForce {
            strength: Strength::Even,
            mix: Mix::Tanks,
            tank: Some("t80b".into()),
            mech: None,
            scale_pct: None,
        };
        let f = auto(&even, BattleMission::Attack, 6, red, 1987, &ds).unwrap();
        assert_eq!(vehicles(&f), 6);
        assert!(f.iter().all(|p| p.vehicle == "t80b"), "the chosen tank");
    }

    #[test]
    fn combined_arms_attack_leads_with_recon_and_carries_squads() {
        let ds = ds();
        let red = ds.orbat("generic-opfor").unwrap();
        let a =
            AutoForce { strength: Strength::Doctrinal, mix: Mix::Combined, tank: None, mech: None, scale_pct: None };
        let f = auto(&a, BattleMission::Defend, 8, red, 1987, &ds).unwrap();
        assert_eq!(f[0].role(), PlatoonRole::Recon);
        let mech = f.iter().find(|p| p.role() == PlatoonRole::Mech).unwrap();
        assert_eq!((mech.vehicle.as_str(), mech.squad.as_deref()), ("bmp2", Some("mr_squad")));
        assert!(f.len() <= MAX_ENEMY_PLATOONS + 1);
    }

    /// Era is data: a 1980 Blue tank platoon gets the A0, a 2005 one the A2; the mech platoon rides
    /// the M113A2 before the Bradley (1981; TODO NAT11), the M113A1 before 1979 (TODO NAT4) and has no
    /// carrier before 1964.
    #[test]
    fn templates_fill_with_the_vehicle_in_service() {
        let ds = ds();
        let blue = ds.orbat("western-combined").unwrap();
        let t = blue.template("tank").unwrap();
        assert_eq!(vehicle_for(t, 1980, &ds).as_deref(), Some("m1"));
        assert_eq!(vehicle_for(t, 2005, &ds).as_deref(), Some("m1a2_sep"));
        assert_eq!(spec(blue.template("mech").unwrap(), None, 1980, &ds).unwrap().vehicle, "m113a2");
        assert_eq!(spec(blue.template("mech").unwrap(), None, 1985, &ds).unwrap().vehicle, "m2_bradley");
        assert_eq!(spec(blue.template("mech").unwrap(), None, 1978, &ds).unwrap().vehicle, "m113a1");
        assert!(spec(blue.template("mech").unwrap(), None, 1963, &ds).is_err());
        assert_eq!(blue.callsign(2, 3), "2-3");
        assert_eq!(ds.orbat("generic-opfor").unwrap().callsign(21, 2), "212");
    }
}
