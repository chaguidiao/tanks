//! The client's string table (TODO J7, DESIGN.md §11 "localisation-ready strings"). UI text is
//! looked up by id: `lang::t("main.quick")`, or `lang::f("main.resume", &[("name", s)])` for
//! texts with `{name}` placeholders. English (`data/lang/en.ron`) is built in and the only
//! language shipped; a translation in `data/lang/<code>.ron` (chosen with `TANKS_LANG=<code>`)
//! overrides the ids it has. No translation is shipped or planned.
//!
//! Screens move to the table one at a time (title, main menu and the scenario lists first);
//! text still written in place is English. A missing id shows as the id itself, and a test
//! checks that every id used in the source is in the English table.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const EN: &str = include_str!("../../../data/lang/en.ron");

fn parse(src: &str) -> Result<BTreeMap<String, String>, String> {
    ron::from_str(src).map_err(|e| e.to_string())
}

fn table() -> &'static BTreeMap<String, String> {
    static T: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = parse(EN).expect("data/lang/en.ron parses");
        // A translation (none ships): `TANKS_LANG=<code>` reads `data/lang/<code>.ron` from the
        // working directory's data folder and overrides the ids it has.
        if let Ok(code) = std::env::var("TANKS_LANG")
            && code != "en"
            && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            match std::fs::read_to_string(format!("data/lang/{code}.ron"))
                .map_err(|e| e.to_string())
                .and_then(|s| parse(&s))
            {
                Ok(tr) => t.extend(tr),
                Err(e) => eprintln!("language {code}: {e}; using English"),
            }
        }
        t
    })
}

/// The text for `id` (the id itself if the table lacks it).
pub fn t(id: &str) -> &'static str {
    match table().get(id) {
        Some(s) => s.as_str(),
        None => leak(id),
    }
}

/// The text for `id` with its `{name}` placeholders filled in.
pub fn f(id: &str, args: &[(&str, &str)]) -> String {
    let mut s = t(id).to_owned();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// Missing ids are rare (a test catches them); keep one copy of each.
fn leak(id: &str) -> &'static str {
    static MISSING: OnceLock<std::sync::Mutex<BTreeMap<String, &'static str>>> = OnceLock::new();
    let mut m = MISSING.get_or_init(Default::default).lock().expect("lang lock");
    m.entry(id.to_owned()).or_insert_with(|| Box::leak(id.to_owned().into_boxed_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(f("main.resume", &[("name", "HOLD THE VILLAGE")]), "RESUME  HOLD THE VILLAGE");
        assert_eq!(t("no.such.id"), "no.such.id");
    }

    #[test]
    fn every_id_used_in_the_source_is_in_the_english_table() {
        let en = parse(EN).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![dir.clone()];
        let mut missing = Vec::new();
        while let Some(p) = files.pop() {
            if p.is_dir() {
                files.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if p.extension().is_none_or(|e| e != "rs") || p.ends_with("lang.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            for pat in ["lang::t(\"", "lang::f(\""] {
                for (i, _) in src.match_indices(pat) {
                    let rest = &src[i + pat.len()..];
                    let id = &rest[..rest.find('"').unwrap()];
                    if !en.contains_key(id) {
                        missing.push(format!("{}: {id}", p.display()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn every_text_is_upper_case_like_the_rest_of_the_ui() {
        for (id, s) in parse(EN).unwrap() {
            // Placeholders are lower-case names.
            let text: String = s.split('{').map(|p| p.split_once('}').map_or(p, |(_, r)| r)).collect();
            assert_eq!(text, text.to_uppercase(), "{id}");
        }
    }
}
