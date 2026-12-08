//! Generated briefing text: terse, in the radio style of the authored scenarios (CLAUDE.md:
//! callsigns, grid, direction, no flavour text). The enemy is described as the picture would
//! estimate it: types and an approximate number of platoons.

use sim_data::{BattleMission, BattleParams, DataSet, ScenarioDef};
use terrain::Vec2;

use crate::forces::{PlatoonSpec, base_id};
use crate::site::{Site, bearing_deg};

/// "NORTH-EAST" for a compass bearing.
pub fn compass(deg: f64) -> &'static str {
    const P: [&str; 8] = ["NORTH", "NORTH-EAST", "EAST", "SOUTH-EAST", "SOUTH", "SOUTH-WEST", "WEST", "NORTH-WEST"];
    P[((deg.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// 100 m grid, as the client shows it ("EEE NNN").
pub fn grid(p: Vec2) -> String {
    let e = (p[0].max(0.0) / 100.0).floor() as i64;
    let n = (p[1].max(0.0) / 100.0).floor() as i64;
    format!("{:03} {:03}", e % 1000, n % 1000)
}

fn names(ds: &DataSet, f: &[PlatoonSpec]) -> String {
    let mut v: Vec<String> = Vec::new();
    for p in f {
        let n = match p.vehicle.split_once('~') {
            Some((b, cfg)) => format!("{} ({})", ds.vehicle(b).map_or(b.to_uppercase(), |d| d.name.clone()), cfg),
            None => ds.vehicle(base_id(&p.vehicle)).map_or(p.vehicle.to_uppercase(), |d| d.name.clone()),
        };
        if !v.contains(&n) {
            v.push(n);
        }
    }
    v.join(", ")
}

fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} AND {last}", rest.join(", ")),
    }
}

pub fn briefing(
    def: &ScenarioDef,
    p: &BattleParams,
    ds: &DataSet,
    player: &[PlatoonSpec],
    enemy: &[PlatoonSpec],
    site: &Site,
    length_min: u32,
) -> String {
    let obj = def.objectives.first().map_or("THE OBJECTIVE".to_owned(), |o| format!("OBJ {}", o.name));
    let at = grid(site.objective);
    let enemy_from = compass(bearing_deg(site.objective, site.enemy_zone));
    let player_from = compass(bearing_deg(site.objective, site.player_zone));
    let enemy_side = &def.sides[1].name;
    let n = enemy.len();
    let strength = if n == 1 { "ABOUT ONE PLATOON".to_owned() } else { format!("ABOUT {n} PLATOONS") };
    let verb = match p.mission {
        BattleMission::Attack => format!("HOLDS {obj}, GRID {at}"),
        BattleMission::ReconInForce => format!("SCREENS FORWARD OF {obj}, GRID {at}, AND IS EXPECTED TO FALL BACK"),
        BattleMission::Defend | BattleMission::Delay => {
            format!("IS EXPECTED TO ATTACK {obj}, GRID {at}, FROM THE {enemy_from}")
        }
        BattleMission::Waves => {
            format!("IS EXPECTED TO ATTACK {obj}, GRID {at}, FROM THE {enemy_from}, IN TWO ECHELONS")
        }
        BattleMission::Meeting => format!("IS ADVANCING ON {obj}, GRID {at}, FROM THE {enemy_from}"),
    };
    let situation = format!("SITUATION: A {enemy_side} FORCE OF {strength} ({}) {verb}.", names(ds, enemy));
    let platoons: Vec<String> =
        def.sides[0].units.iter().filter_map(|u| u.platoon.clone()).fold(Vec::new(), |mut v, pc| {
            if !v.contains(&pc) {
                v.push(pc);
            }
            v
        });
    let who = format!(
        "{} {} ({})",
        if platoons.len() == 1 { "PLATOON" } else { "PLATOONS" },
        list(&platoons),
        names(ds, player)
    );
    let task = match p.mission {
        BattleMission::Attack | BattleMission::ReconInForce => format!(
            "ATTACK FROM THE {player_from} AND SEIZE {obj} WITHIN {length_min} MINUTES. HOLD IT UNCONTESTED FOR 2 MINUTES TO WIN."
        ),
        BattleMission::Defend | BattleMission::Waves => {
            format!("DEFEND {obj} FOR {length_min} MINUTES. THE ENEMY WINS BY HOLDING IT UNCONTESTED FOR 2 MINUTES.")
        }
        BattleMission::Delay => format!(
            "DELAY THE ENEMY FORWARD OF {obj}, THEN HOLD IT; {length_min} MINUTES IN ALL. TRADE GROUND FOR TIME, DO NOT GET FIXED. THE ENEMY WINS BY HOLDING {obj} UNCONTESTED FOR 2 MINUTES."
        ),
        BattleMission::Meeting => format!(
            "ADVANCE FROM THE {player_from} AND SECURE {obj}. EITHER SIDE WINS BY HOLDING IT UNCONTESTED FOR 2 MINUTES; NO HOLDER AT {length_min} MINUTES IS A DRAW."
        ),
    };
    let mission = format!("MISSION: {who} {task} A SIDE THAT LOSES 70 % OF ITS VEHICLES LOSES.");
    let mut support = Vec::new();
    for b in &def.sides[0].fire_support {
        let name = ds.fires.battery(&b.battery).map_or(b.battery.to_uppercase(), |d| d.name.clone());
        support.push(format!("{} ({name}) IN SUPPORT.", b.callsign));
    }
    if def.sides[0].fire_support.is_empty() {
        support.push("NO FIRE SUPPORT.".into());
    }
    if !def.sides[0].obstacles.is_empty() {
        support.push(format!("A MINEFIELD COVERS THE APPROACH FROM THE {enemy_from}."));
    }
    if !def.sides[0].supply_points.is_empty() {
        support.push("SP 1 BEHIND YOUR START HOLDS UNLIMITED FUEL AND AMMUNITION.".into());
    }
    if !def.sides[1].fire_support.is_empty() {
        support.push("ENEMY ARTILLERY EXPECTED.".into());
    }
    // Crew quality (TODO Q7), when it is not the data as written.
    for (k, who) in [(0, "YOUR"), (1, "ENEMY")] {
        if let Some(l) = def.sides[k].crew.as_deref().and_then(|c| ds.crew.level(c)) {
            support.push(format!("{who} CREWS: {}.", l.name));
        }
    }
    for r in &def.sides[0].radars {
        let name = ds.fires.radar(&r.radar).map_or(r.radar.to_uppercase(), |d| d.name.clone());
        support.push(format!("{} ({name}) LOCATES ENEMY BATTERIES THAT FIRE INTO ITS SECTOR.", r.callsign));
    }
    if !def.sides[1].radars.is_empty() {
        support.push("THE ENEMY HAS A WEAPON-LOCATING RADAR: EXPECT COUNTER-BATTERY FIRE.".into());
    }
    if !def.sides[1].obstacles.is_empty() {
        support.push("EXPECT OBSTACLES ON THE APPROACH.".into());
    }
    if !def.sides[0].demolitions.is_empty() {
        support.push("BRIDGES ON THE ENEMY APPROACH ARE PREPARED FOR DEMOLITION: BLOWN WHEN HE CLOSES ON THEM.".into());
    }
    if !def.sides[1].demolitions.is_empty() {
        support.push("EXPECT BRIDGES ON THE APPROACH TO BE BLOWN.".into());
    }
    let (h, m) = (def.start_time_s / 3600, def.start_time_s / 60 % 60);
    let w = &def.weather;
    let conditions = format!(
        "CONDITIONS: {}-{:02}-{:02} {h:02}:{m:02}, {}, WIND FROM {:03.0} AT {:.1} M/S.",
        def.date.0,
        def.date.1,
        def.date.2,
        w.preset.to_uppercase(),
        w.wind_from_deg,
        w.wind_speed_mps
    );
    let assists = p.assists.names();
    let assists = format!("ASSISTS: {}.", if assists.is_empty() { "NONE".to_owned() } else { assists.join(", ") });
    let realism = p.realism.names();
    let realism = if realism.is_empty() { String::new() } else { format!("\nREALISM: {}.", realism.join(", ")) };
    format!("{situation}\n\n{mission}\n\nSUPPORT: {}\n\n{conditions}\n{assists}{realism}", support.join(" "))
}
