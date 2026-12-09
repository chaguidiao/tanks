//! Typed orders (TODO G7; DESIGN.md §9.5): a strict front-end to the existing commands. A line
//! such as `1 MOVE TO 038 033 IN WEDGE` or `ARTY 1 FIRE SMOKE AT 0402 0338` becomes the same
//! `Command` the buttons send; nothing here reaches past the side's picture. Rule-based: a fixed
//! grammar of callsign, verb and arguments, so a line either parses exactly or is refused with
//! the reason.

use ai::picture::{FireKind, PerceivedWorld, PlatoonId, PositionKind, WeaponsStatus};

type Vec2 = [f64; 2];
use sim::{Addressee, Command, SmokeMode};
use sim_data::{Formation, Technique};

use crate::format;

/// What a line asks for: commands to send, a code word to release, and the radio echo.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub cmds: Vec<Command>,
    pub code_word: Option<u8>,
    pub echo: String,
}

pub const EXAMPLES: &str = "1 MOVE TO 038 033 IN WEDGE · 2 OCCUPY 041 033 FACING NE · ARTY 1 FIRE 040 034";

/// What a typed order can name: the side's platoons (id, callsign, technique, centre), batteries
/// (id, callsign) and supply points (id, position), from its picture.
#[derive(Debug, Clone, Default)]
pub struct Directory {
    pub platoons: Vec<(PlatoonId, String, Technique, Option<Vec2>)>,
    pub batteries: Vec<(u32, String)>,
    pub supply: Vec<(u32, Vec2)>,
}

impl Directory {
    pub fn of(pic: &PerceivedWorld) -> Self {
        Self {
            platoons: pic
                .platoons
                .iter()
                .map(|p| (p.id, p.callsign.clone(), p.technique, centroid(pic, p.id)))
                .collect(),
            batteries: pic.fire_support.iter().map(|b| (b.id, b.callsign.clone())).collect(),
            supply: pic.supply_points.iter().map(|s| (s.id, s.pos)).collect(),
        }
    }
}

fn formation_name(f: Formation) -> &'static str {
    match f {
        Formation::Column => "COLUMN",
        Formation::StaggeredColumn => "STAGGERED COLUMN",
        Formation::Wedge => "WEDGE",
        Formation::Vee => "VEE",
        Formation::Line => "LINE",
        Formation::EchelonLeft => "ECHELON LEFT",
        Formation::EchelonRight => "ECHELON RIGHT",
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_ascii_uppercase().replace([',', '.', ';'], " ").split_whitespace().map(str::to_owned).collect()
}

/// A grid reference at the head of `t`: `[GRID] EEE NNN` (100 m), `EEEE NNNN` (10 m), or the same
/// digits run together; the centre of the square. Returns it and the tokens used.
fn grid(t: &[String]) -> Option<(Vec2, usize)> {
    let skip = usize::from(t.first().is_some_and(|w| w == "GRID"));
    let t = &t[skip..];
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let at = |e: &str, n: &str| -> Option<Vec2> {
        let (cell, len) = match e.len() {
            3 => (100.0, 3),
            4 => (10.0, 4),
            _ => return None,
        };
        (n.len() == len).then_some(())?;
        Some([e.parse::<f64>().ok()? * cell + cell / 2.0, n.parse::<f64>().ok()? * cell + cell / 2.0])
    };
    match t {
        [e, n, ..] if digits(e) && digits(n) && e.len() == n.len() => at(e, n).map(|p| (p, skip + 2)),
        [en, ..] if digits(en) && (en.len() == 6 || en.len() == 8) => {
            let h = en.len() / 2;
            at(&en[..h], &en[h..]).map(|p| (p, skip + 1))
        }
        _ => None,
    }
}

/// A compass direction: N, NE, ... NNW; four digits as mils; else degrees (optionally `DEG`).
fn direction(t: &[String]) -> Option<(f64, usize)> {
    let w = t.first()?;
    let points = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
    if let Some(i) = points.iter().position(|p| p == w) {
        return Some((i as f64 * std::f64::consts::TAU / 16.0, 1));
    }
    let n: f64 = w.parse().ok()?;
    if w.len() == 4 && t.get(1).is_none_or(|x| x != "DEG") {
        return Some((n / 6400.0 * std::f64::consts::TAU, 1));
    }
    let used = if t.get(1).is_some_and(|x| x == "DEG" || x == "DEGREES") { 2 } else { 1 };
    (0.0..=360.0).contains(&n).then_some((n.to_radians(), used))
}

fn formation(t: &[String]) -> Option<(Formation, usize)> {
    let a = t.first()?.as_str();
    let b = t.get(1).map(String::as_str);
    Some(match (a, b) {
        ("STAGGERED", Some("COLUMN")) => (Formation::StaggeredColumn, 2),
        ("STAGGERED", _) => (Formation::StaggeredColumn, 1),
        ("ECHELON", Some("LEFT")) => (Formation::EchelonLeft, 2),
        ("ECHELON", Some("RIGHT")) => (Formation::EchelonRight, 2),
        ("COLUMN", _) => (Formation::Column, 1),
        ("WEDGE", _) => (Formation::Wedge, 1),
        ("VEE", _) => (Formation::Vee, 1),
        ("LINE", _) => (Formation::Line, 1),
        _ => return None,
    })
}

fn technique(w: &str) -> Option<Technique> {
    match w {
        "TRAVELING" | "TRAVELLING" => Some(Technique::Traveling),
        "OVERWATCH" => Some(Technique::TravelingOverwatch),
        "BOUNDING" => Some(Technique::BoundingOverwatch),
        _ => None,
    }
}

fn centroid(pic: &PerceivedWorld, p: PlatoonId) -> Option<Vec2> {
    let pv = pic.platoon(p)?;
    let pts: Vec<Vec2> = pv.members.iter().filter_map(|m| pic.unit(*m)).map(|u| u.pos).collect();
    (!pts.is_empty()).then(|| {
        let n = pts.len() as f64;
        [pts.iter().map(|q| q[0]).sum::<f64>() / n, pts.iter().map(|q| q[1]).sum::<f64>() / n]
    })
}

/// Parse one typed order against the side's picture and its doctrine's code words.
pub fn parse(text: &str, dir: &Directory, code_words: &[String]) -> Result<Parsed, String> {
    let t = words(text);
    if t.is_empty() {
        return Err("NOTHING TYPED".into());
    }
    // Code words: CODE WORD <WORD>, or SEND <WORD>.
    let word = match t.as_slice() {
        [c, w, x, ..] if c == "CODE" && w == "WORD" => Some(x),
        [s, x, ..] if s == "SEND" => Some(x),
        _ => None,
    };
    if let Some(x) = word {
        let i = code_words.iter().position(|w| w.eq_ignore_ascii_case(x)).ok_or(format!("NO CODE WORD {x}"))?;
        return Ok(Parsed { cmds: Vec::new(), code_word: Some(i as u8), echo: format!("CODE WORD {x}.") });
    }
    // A battery: its callsign (one to three words), then FIRE.
    for n in (1..=3).rev() {
        let Some(head) = t.get(..n) else { continue };
        let cs = head.join(" ");
        let Some(&(battery, _)) = dir.batteries.iter().find(|b| b.1.eq_ignore_ascii_case(&cs)) else { continue };
        let rest = &t[n..];
        if rest.first().is_none_or(|w| w != "FIRE") {
            return Err(format!("{cs}: FIRE IS THE ONLY ORDER FOR A BATTERY"));
        }
        let mut i = 1;
        let kind = match rest.get(i).map(String::as_str) {
            Some("HE") => {
                i += 1;
                FireKind::He
            }
            Some("SMOKE") => {
                i += 1;
                FireKind::Smoke
            }
            _ => FireKind::He,
        };
        if rest.get(i).is_some_and(|w| w == "AT") {
            i += 1;
        }
        let (at, used) = grid(&rest[i..]).ok_or(format!("{cs} FIRE: WHERE? (GRID EEE NNN)"))?;
        i += used;
        let volleys = rest.get(i).and_then(|w| w.parse::<u32>().ok()).unwrap_or(3).clamp(1, 12);
        let what = if kind == FireKind::Smoke { "SMOKE" } else { "HE" };
        return Ok(Parsed {
            cmds: vec![Command::CallForFire { battery, at, kind, volleys }],
            code_word: None,
            echo: format!("TO {cs}: FIRE {what}, GRID {}, {volleys} VOLLEYS.", format::grid(at)),
        });
    }
    // Platoons: a callsign (PLATOON/PLT and ordinal suffixes allowed), or ALL.
    let mut k = usize::from(t[0] == "PLATOON" || t[0] == "PLT");
    let name = t.get(k).ok_or("WHICH PLATOON?")?;
    let bare = name.trim_end_matches("ST").trim_end_matches("ND").trim_end_matches("RD").trim_end_matches("TH");
    let platoons: Vec<(PlatoonId, String)> = if name == "ALL" {
        dir.platoons.iter().map(|p| (p.0, p.1.clone())).collect()
    } else {
        let p = dir
            .platoons
            .iter()
            .find(|p| p.1.eq_ignore_ascii_case(name) || (!bare.is_empty() && p.1.eq_ignore_ascii_case(bare)))
            .ok_or(format!("NO PLATOON {name}"))?;
        vec![(p.0, p.1.clone())]
    };
    let info = |p: PlatoonId| dir.platoons.iter().find(|x| x.0 == p);
    k += 1;
    let rest = &t[k..];
    let verb = rest.first().ok_or("ORDER? (MOVE, OCCUPY, HALT, RESUME, WEAPONS, SMOKE, FORMATION, ...)")?;
    let who = if name == "ALL" { "ALL".to_owned() } else { platoons[0].1.clone() };
    let each = |f: &dyn Fn(PlatoonId) -> Command| platoons.iter().map(|(p, _)| f(*p)).collect::<Vec<_>>();
    let (cmds, what): (Vec<Command>, String) = match verb.as_str() {
        "MOVE" => {
            let mut i = 1 + usize::from(rest.get(1).is_some_and(|w| w == "TO"));
            let (to, used) = grid(&rest[i..]).ok_or("MOVE TO WHERE? (GRID EEE NNN)")?;
            i += used;
            let (mut form, mut tech) = (None, None);
            while let Some(w) = rest.get(i) {
                if w == "IN" {
                    i += 1;
                } else if let Some((f, n)) = formation(&rest[i..]) {
                    form = Some(f);
                    i += n;
                } else if let Some(tc) = technique(w) {
                    tech = Some(tc);
                    i += 1;
                } else {
                    return Err(format!("MOVE: WHAT IS {w}?"));
                }
            }
            let cmds = platoons
                .iter()
                .map(|(p, _)| Command::PlatoonMove {
                    platoon: *p,
                    destination: to,
                    via: vec![],
                    formation: form,
                    technique: tech.or_else(|| info(*p).map(|v| v.2)).unwrap_or(Technique::Traveling),
                    speed_limit_mps: None,
                })
                .collect();
            let fm = form.map_or(String::new(), |f| format!(" IN {}", formation_name(f)));
            (cmds, format!("MOVE TO GRID {}{fm}", format::grid(to)))
        }
        "HALT" | "STOP" => (each(&|p| Command::Halt { to: Addressee::Platoon(p) }), "HALT".into()),
        "RESUME" | "CONTINUE" => (each(&|p| Command::Resume { to: Addressee::Platoon(p) }), "RESUME".into()),
        "OCCUPY" => {
            let mut i = 1 + usize::from(rest.get(1).is_some_and(|w| w == "BP" || w == "POSITION"));
            let (at, used) = grid(&rest[i..]).ok_or("OCCUPY WHERE? (GRID EEE NNN)")?;
            i += used;
            let (mut facing, mut kind, mut radius) = (None, PositionKind::HullDown, 250.0);
            while let Some(w) = rest.get(i) {
                match w.as_str() {
                    "FACING" => {
                        let (d, n) = direction(&rest[i + 1..]).ok_or("FACING WHICH WAY? (N, NE, .. OR MILS)")?;
                        facing = Some(d);
                        i += 1 + n;
                    }
                    "HULL-DOWN" | "HULLDOWN" => {
                        kind = PositionKind::HullDown;
                        i += 1;
                    }
                    "TURRET-DOWN" | "TURRETDOWN" => {
                        kind = PositionKind::TurretDown;
                        i += 1;
                    }
                    "RADIUS" => {
                        radius = rest.get(i + 1).and_then(|r| r.parse::<f64>().ok()).ok_or("RADIUS IN METRES")?;
                        radius = radius.clamp(50.0, 600.0);
                        i += 2;
                    }
                    _ => return Err(format!("OCCUPY: WHAT IS {w}?")),
                }
            }
            let facing = facing.ok_or("OCCUPY: FACING WHICH WAY?")?;
            let cmds = each(&|p| Command::OccupyPosition { platoon: p, centre: at, radius_m: radius, facing, kind });
            let k = if kind == PositionKind::TurretDown { "TURRET-DOWN" } else { "HULL-DOWN" };
            (cmds, format!("OCCUPY BP GRID {}, FACING {} MILS, {k}", format::grid(at), format::mils(facing)))
        }
        "WEAPONS" => {
            let status = match rest.get(1).map(String::as_str) {
                Some("HOLD") => WeaponsStatus::Hold,
                Some("TIGHT") => WeaponsStatus::Tight,
                Some("FREE") => WeaponsStatus::Free,
                _ => return Err("WEAPONS HOLD, TIGHT OR FREE".into()),
            };
            (each(&|p| Command::WeaponsControl { to: Addressee::Platoon(p), status }), format!("WEAPONS {}", rest[1]))
        }
        "SMOKE" => (each(&|p| Command::Smoke { to: Addressee::Platoon(p), mode: SmokeMode::Screen }), "SMOKE".into()),
        "BREAK" if rest.get(1).is_some_and(|w| w == "CONTACT") => {
            (each(&|p| Command::BreakContact { platoon: p }), "BREAK CONTACT".into())
        }
        "DISMOUNT" => (each(&|p| Command::Dismount { platoon: p }), "DISMOUNT".into()),
        "MOUNT" => (each(&|p| Command::Mount { platoon: p }), "MOUNT".into()),
        "FORMATION" => {
            let (f, _) =
                formation(&rest[1..]).ok_or("FORMATION: COLUMN, STAGGERED, WEDGE, VEE, LINE, ECHELON LEFT/RIGHT")?;
            (each(&|p| Command::SetFormation { platoon: p, formation: f }), format!("FORMATION {}", formation_name(f)))
        }
        "RESUPPLY" => {
            let mut cmds = Vec::new();
            for (p, cs) in &platoons {
                let c = info(*p).and_then(|v| v.3).ok_or(format!("{cs}: NO VEHICLES"))?;
                let sp = dir
                    .supply
                    .iter()
                    .min_by(|a, b| {
                        let d = |q: Vec2| (q[0] - c[0]).hypot(q[1] - c[1]);
                        d(a.1).total_cmp(&d(b.1))
                    })
                    .ok_or("NO SUPPLY POINT")?;
                cmds.push(Command::Resupply { platoon: *p, point: sp.0 });
            }
            (cmds, "RESUPPLY AT THE NEAREST SUPPLY POINT".into())
        }
        v => {
            return Err(format!(
                "UNKNOWN ORDER {v}: USE MOVE, OCCUPY, HALT, RESUME, WEAPONS, SMOKE, BREAK CONTACT, DISMOUNT, MOUNT, FORMATION, RESUPPLY"
            ));
        }
    };
    Ok(Parsed { cmds, code_word: None, echo: format!("TO {who}: {what}.") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic() -> Directory {
        Directory {
            platoons: ["1", "2", "3-D"]
                .iter()
                .enumerate()
                .map(|(i, cs)| {
                    (PlatoonId(i as u32 + 1), (*cs).to_owned(), Technique::Traveling, Some([1000.0, 1000.0]))
                })
                .collect(),
            batteries: vec![(0, "ARTY 1".into())],
            supply: vec![(4, [500.0, 500.0])],
        }
    }

    #[test]
    fn a_move_with_a_formation_becomes_a_platoon_move() {
        let r = parse("1 move to 038 033 in wedge", &pic(), &[]).unwrap();
        match &r.cmds[..] {
            [Command::PlatoonMove { platoon, destination, formation, .. }] => {
                assert_eq!(*platoon, PlatoonId(1));
                assert_eq!(*destination, [3850.0, 3350.0]);
                assert_eq!(*formation, Some(Formation::Wedge));
            }
            c => panic!("{c:?}"),
        }
        assert_eq!(r.echo, "TO 1: MOVE TO GRID 038 033 IN WEDGE.");
        // Ten-metre grids and run-together digits.
        let r = parse("2ND MOVE 03804 03250", &pic(), &[]);
        assert!(r.is_err(), "five digits are not a grid");
        let r = parse("PLT 2 MOVE GRID 03800325", &pic(), &[]).unwrap();
        assert!(matches!(r.cmds[0], Command::PlatoonMove { destination: [3805.0, 3255.0], .. }));
    }

    #[test]
    fn occupy_weapons_battery_and_code_word() {
        let r = parse("2 OCCUPY BP 041 033 FACING NE TURRET-DOWN", &pic(), &[]).unwrap();
        match &r.cmds[0] {
            Command::OccupyPosition { facing, kind, .. } => {
                assert!((facing - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
                assert_eq!(*kind, PositionKind::TurretDown);
            }
            c => panic!("{c:?}"),
        }
        assert!(parse("2 OCCUPY 041 033", &pic(), &[]).is_err(), "a facing is required");
        let r = parse("3-d weapons hold", &pic(), &[]).unwrap();
        assert!(matches!(r.cmds[0], Command::WeaponsControl { status: WeaponsStatus::Hold, .. }));
        let r = parse("ARTY 1 FIRE SMOKE AT 040 034 2", &pic(), &[]).unwrap();
        assert!(matches!(r.cmds[0], Command::CallForFire { kind: FireKind::Smoke, volleys: 2, .. }));
        let words = ["HAMMER".to_owned(), "ANVIL".to_owned()];
        assert_eq!(parse("code word anvil", &pic(), &words).unwrap().code_word, Some(1));
        assert!(parse("4 HALT", &pic(), &words).is_err());
        assert_eq!(parse("ALL HALT", &pic(), &words).unwrap().cmds.len(), 3);
    }

    #[test]
    fn resupply_goes_to_the_nearest_supply_point() {
        let r = parse("1 RESUPPLY", &pic(), &[]).unwrap();
        assert!(matches!(r.cmds[0], Command::Resupply { platoon: PlatoonId(1), point: 4 }));
    }
}
