//! The duel harness (`tanks-headless duel`), mutual mode (TODO I3): both crews fight, and every
//! trial ends with one side out of the fight or both still in it.

use std::process::Command;

#[test]
fn a_mutual_duel_reports_who_kills_first() {
    let out = Command::new(env!("CARGO_BIN_EXE_tanks-headless"))
        .args(["duel", "--shooter", "m1", "--target", "t72a", "--year", "1985", "--mutual", "--trials", "20"])
        .args(["--ranges", "1500"])
        .output()
        .expect("run tanks-headless");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().expect("header").split(',').collect();
    let row: Vec<&str> = lines.next().expect("a row").split(',').collect();
    let col = |name: &str| -> f64 {
        let i = head.iter().position(|h| *h == name).unwrap_or_else(|| panic!("no {name} in {head:?}"));
        row[i].parse().unwrap()
    };
    let (a, b, n) = (col("shooter_wins"), col("target_wins"), col("both_survive"));
    assert!((a + b + n - 1.0).abs() < 1e-6, "{a} + {b} + {n}");
    // 1985, M1 against T-72A at 1.5 km: both can kill the other from the front (M7e pairing), the
    // M1 more often (faster laying, thermal sight).
    assert!(a > b && b > 0.0, "{a} {b}");
}
