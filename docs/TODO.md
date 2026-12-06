# Master to-do list

The single place to track what is not done. Last consolidated 2026-10-21 from: `DESIGN.md` §2.2, §9.5, §11, §13, §13.1 (Deferred lists), §13.2; `TERRAIN.md` §5, §7–9; the archived plans; the user guide's stated limits; the retired `KNOWN-ISSUES.md`. No `TODO`/`FIXME` markers exist in code.

How to use: items have an id (phase letter + number); each item lives in one place only (M8-0 items keep their old id in brackets). Tick `[x]` when done and say so in the commit; when a phase ends, update `DESIGN.md` §13.1 and move finished items to the "Done" note at the bottom. Add new deferrals here first, not into scattered "Deferred" lines. Nothing below is scheduled until the order is agreed; **bold** = suggested next.

Rules for every item (CLAUDE.md): data in `data/**/*.ron` with source and confidence, no `if era`, sim stays graphics-agnostic, golden hash changes only deliberately, balance batches/duel harness re-run when tuning moves, docs updated.

## Waiting on the user (decisions; check here first)
Added 2026-10-21. Remove a line when it is decided, and record the decision on the item it belongs to.
- (2026-11-29, closed) Quick battle and workshop plan: recommendations accepted, design left to Claude, target 0.1.4 (DESIGN.md §14 #42)
- (2026-12-06, closed) M8e plan decisions: the user handed the lead to Claude (`docs/plans/PRODUCTION-ROADMAP.md`); the recommendations of `M8E-RECON-COMMS.md` §7 accepted
- (2026-12-06) AIR plan `docs/plans/AIR-SUPPORT.md`: 18 decisions in §12 with recommendations; nothing built before they are agreed
- (2026-12-06) Production roadmap R1–R11 to 1.0 (`docs/plans/PRODUCTION-ROADMAP.md`); tags and pushes wait for the user
- (Earlier, closed) The user hand-played M8d (DELIBERATE BREACH) and did the hand checks (PT18, PT23, PT24, PT28); 0.1.4 release deferred by the user (K5)

## Phase map (v1.x = M8, v1.5 = M9, then v2+)

| Phase | Theme | Depends on |
|---|---|---|
| M8-0 | Housekeeping and prerequisites (do first, small) | none |
| M8h1a | Buildings for infantry: attributes, identity, foot mobility, narrow streets (existing villages) | M8-0 |
| M8b-a | Infantry core: squads, mount/dismount, detection, tank gunnery vs infantry | M8h1a |
| M8b-b | Anti-tank teams: ATGM/RPG, close-in vulnerability | M8b-a |
| M8f1 / M8g1 | AI vs infantry, use of buildings; full mount/dismount controls, editor placement | M8b-b |
| M8h1b | Towns: town blocks, streets, settlement interiors | M8f1 |
| M8c | Logistics: resupply, recovery | none (placed here by priority) |
| PT | Newcomer playtest findings (2026-11-06): bugs, UX, balance checks | none; order not agreed |
| M8d | Engineers, obstacles, minefields, bridges, destruction | M8b, M8c optional |
| M8e | Recon, communications, identification | M8b |
| M8f2 | Commander AI proper (COA, OPFOR plans, auto-commander, fire-support AI, cross/depth fire, hides) | M8b–e |
| M8g2 | Remaining plans and control UX | M8f2 |
| M8h2 | Real-world import, generator, seasons | independent; before big map content |
| M8i | Content and scenarios (ongoing, after each capability phase) | the phase each scenario exercises |
| M8j | Shell, editors, AAR, accessibility | independent; fill gaps |
| QB | Quick battle generator, vehicle workshop, what-if batch, arcade assists (plan `docs/plans/QB-QUICK-BATTLE-WORKSHOP.md`) | none (no sim change); in 0.1.4 |
| M8k | Release and platform | first tag in M8-0 (Z3); rest independent |
| ENG | Engine, performance, fidelity backlog | N2/N6 in M8-0, rest as touched |
| M9 | Tier 3 speculative systems | M8 |
| AIR | Air support: manned attack aircraft and attack helicopters (no unmanned systems, CLAUDE.md scope rule) | M8f2 (fire-support AI), M7d call for fire |
| V2+ | Campaign, multiplayer, aviation, optional extras | later |

**Order:** M8-0 → M8h1a → M8b-a → M8b-b → M8f1 + M8g1 → M8h1b → M8c → M8d → M8e → M8f2 → M8g2. M8h2, M8i, M8j, M8k interleave (M8i after each capability phase).

Why:
- Only the building data infantry needs comes before infantry (M8h1a, on the existing villages); full towns (M8h1b) wait until infantry and the building AI give real requirements. Infantry is a built-up-area problem, but the first ambush plays fine in today's villages.
- M8b is split so the infantry core can be tested before anti-tank teams; a minimal dismount command ships with it so it is playable at once.
- The B13 ambush needs the AI reaction (F11) and full controls, so it is the exit of M8f1/M8g1, not of M8b.
- High-level commander AI last, once every unit type it must reason about exists.
- H3 (towns) changes generator output: either put towns on a new recipe/map or re-run the balance batch (Z1) afterwards; decide in Z6.

## M8-0 — Housekeeping and prerequisites (do first, in this order for Z1–Z3)
- [x] Z1 [I7] Balance re-run on seed-7 uplands after the seed fix. **Done 2026-10-21** (`run --summary`, seeds 1–4, full scenario length): the four uplands scenarios hold (Blue wins 16/16, 2–5 lost except `cw-hasty-attack` seed 4 with 0 lost). The `demo` scenarios, unaffected by the seed fix, drift from the M7e tuning note: see I8. `run` now defaults to the time limit + 60 s (a cut-off at the limit stopped one tick early and read as TimeOut)
- [x] Z2 [J8] Screenshot check of the screens changed on 2026-10-21 (scenario select, database, ADJUST tooltip). **Done 2026-10-21**: all readable, nothing clipped; fixed the two findings (J with no battery gave the no-bursts radio text; a 3750 m maximum range read 3.8 KM)
- [x] Z3 [K1, K3] Version string on the title screen (**done 2026-10-21**: footer shows `0.1.0` for the tagged build, the `git describe` id otherwise, `DEV` for a plain cargo build; `release.yml` fails a tag that does not match the Cargo version), then **cut the first tag** (tag `v0.1.0` pushed 2026-10-21 but never ran; released as `v0.1.1` on 2026-10-24; release confirmed by the user 2026-10-24) to run the untested Windows and macOS legs of `release.yml` (§13.1 packaging); tag after Z1–Z2 so it is a checked, balanced build
- [x] Z4 [F9] **Re-check**: wedge routed through a village spends minutes re-planning trailing slots. **Re-checked 2026-10-21**: not reproduced as minutes. A platoon ordered through the village centre (CP) and 700 m beyond: `demo` (101 buildings) wedge/column/line/vee 263–284 s; `uplands` (82 buildings) wedge 295 s, **column 398 s**, the platoon fully halted ≤ 8 s in every run. The smaller effect is real: trailing vehicles detour 100–300 m around buildings and the leader waits for laggards (`max_lag` rule). Likely cause: slots are the leader's point plus a heading-rotated offset (`slot_of`), not points along the route, so in a bending street even a column's trailing slots sit off the street or inside buildings. Fix with H10 (column slots by arc length along the route); re-check again after H3. **Re-checked on the town 2026-10-29** (`headless/tests/m8h.rs`, BUILT-UP ENTER, 1.9 km south to north, 1.2 km in town): column 262 s, wedge 351 s, no stalls
- [x] Z5 [N6, N2] LOS/viewshed/position-search benchmarks first; then set a budget (entities per side at 4× time compression, incl. projected infantry) and do the LOS speed pass (~50 µs at 4 km vs 20 µs goal) only if the budget is broken. **Benchmarks done 2026-10-21** (`tanks-headless bench`, i5-13500T, release): LOS at 4 km mean 30 µs (`demo`) / 18 µs (`uplands`), p95 74 / 58 µs (the old "~50 µs" matches the p95, not the mean); viewshed 3 km/8 m 64–82 ms; BP search 59–73 ms per call (evaluate, threaded); sim 51× real time with 36 entities (`cw-village-defence`), 190× with 17. Projected 60 entities (≈2.8× the LOS pairs) is ≈18× real time here, 4.6× headroom at 4× compression. **Budget decided 2026-10-21:** reasonable speed and memory on the development machine is enough for now; no LOS speed pass. Optimise (N2) and measure on old hardware when performance becomes a real problem; re-run `tanks-headless bench` after infantry lands to watch the trend
- [x] Z6 Short design plan `docs/plans/M8B-INFANTRY.md` covering infantry **and** buildings: entity model (which components infantry uses from §4.4), detection signature, weapons, orders, foot mobility, what infantry needs from buildings (attributes, identity, occupancy), whether towns go on a new map or existing ones are re-balanced, replay/hash impact and whether old replays must still load. Review before coding. **Draft written 2026-10-21** (§9 lists 7 decisions with recommendations); **Reviewed and agreed 2026-10-24**: all seven recommendations accepted (DESIGN.md §14 #29). Scope rule added: tank combat is the theme, so infantry is abstracted unless mounted in an IFV (plan §0). M8h1a and M8b may start; H10 is already done, so it is not in the remaining work.
- Exit: all above ticked; plan agreed.

## M8h1a — Buildings for infantry (before infantry, on existing villages)
Only what infantry needs from buildings; full towns wait for M8h1b.
- [x] H7 Building types with wall thickness/height for LOS and cover values (infantry cover, fields of fire). (Done 2026-10-24: `data/terrain/buildings.ron`, `TerrainData::{floors, squad_capacity, protection}`; DESIGN.md §13.1 M8h1a)
- [x] H8 Building identity in the baked map (ID raster or kept feature list; today only a `building_height` grid): needed by B7, F5, D4. (Done 2026-10-24: `building_id.bin` + `buildings.ron` with entrances, `BAKER_VERSION` 3)
- [x] H9 Foot mobility class and planning raster (forest, steep slopes, into/through buildings); `MobilityClass` today derives only from `VehicleDef`. (Done 2026-10-24: `foot` raster from `data/terrain/foot.ron` and `foot_speed_factor`; buildings entered only through entrances; DESIGN.md §14 #30)
- [x] H10 Narrow streets column-only for vehicles (from D4): formations collapse to column in built-up areas. (Done 2026-10-21, ahead of the rest: slots follow the route by arc length, `ai::formation::route_slot`, so trailing vehicles stay on the street; column through the uplands village 398 → 232 s; 16-seed balance batch neutral)
- Exit: buildings carry type and identity; foot routes through a village; a wedge driving through a village goes to column; baker and hash tests; `BAKER_VERSION` bump. (Met 2026-10-24.)

## M8h1b — Towns (after M8f1)
Plan: `docs/plans/M8H1B-TOWNS.md`, decisions agreed 2026-10-29 (DESIGN.md §14 #35).
- [x] H3 Settlement interiors, town blocks and streets beyond villages — §13.1 M0.5, M6. **Done 2026-10-29**: `terragen::town` (recipe `town`, new recipe `market-town`, map `town`): bent core of closed perimeter blocks round courtyards with a market square and church, residential rows, a concrete high-rise estate, an industrial sector; streets as `street` road features; land cover `town` (built-up); squad cap of 4 per building (`max_squads`); scenario `m8h-town`
- [ ] H11 (2026-10-29) 1 m urban surface layer for LOS (TERRAIN.md §5.4; plan M8H1B §7 #2 deferred): revisit if street LOS reads wrong in play; today streets are ≥ 2 cells wide by construction
- Exit (met 2026-10-29, see DESIGN.md §13.1 M8h1b): a generated town with streets and closed courtyards; generator, baker and sim tests; `BAKER_VERSION` 4; Z4 re-checked on the town (column 262 s, wedge 351 s); `demo` and `uplands` byte-identical, so no balance re-run.

## M8b-a — Infantry core
Scope: abstracted per `docs/plans/M8B-INFANTRY.md` §0. Tank combat is the theme; a dismounted squad is one element with strength, three postures and one burst-fire model, and mounted squads matter only at carrier level.
- [x] B1 Dismount/infantry entity class (squads, mount/dismount from IFVs, small arms, posture, low signature) — §2.2, §13.2. (Done 2026-10-24: `SquadState`/`CarrierState` components, mounted squads from the start, dismount platoons, `sim::infantry`; DESIGN.md §13.1 M8b-a)
- [x] B3 Coaxial MG — §13.1 M3, M7b. (Done 2026-10-24: vehicle `coax` data on every vehicle; the gunner uses it on infantry inside its range unless the men are behind walls and HE is loaded; `sim::smallarms`)
- [x] B4 HE/HEI vs soft targets (25 mm HEI, HE-FRAG on infantry) — §13.1 M7b. (Done 2026-10-24: `lethal_radius_m` on HE and multipurpose rounds, `Effect::Burst`, artillery `personnel_lethal_radius_m`; casualties by spread overlap, posture exposure and building protection)
- [x] B5 Suppression of dismounts (reuse M7d model) — §13.1 M7d. (Done 2026-10-24: suppression per 10 rounds aimed at a squad, decaying with the M7d model; pinned squads do not move and fire slower and less accurately; react-to-contact drill)
- [x] B7 Dismounts occupy buildings (uses H8) — supports F5. (Done 2026-10-24: `Command::OccupyBuilding`, squads ending a move inside a building occupy it up to its capacity; seen and engaged through the facade, protected by its class)
- [x] B8 Tall crops matter for infantry concealment — TERRAIN.md §5.3. (Done 2026-10-24: halted squads in crop land in the crop months show the data's visible fraction)
- [x] B10 Infantry detection signatures: small target size by posture (standing/prone/dug in/in building), thermal contrast, motion cue; spotters in the picture as small contacts. (Done 2026-10-24: posture signature rows, facade sightlines in buildings, thermal crossover share, optical contrast, motion cue; contacts carry vehicle/infantry kind; `tanks-headless detect` CSV)
- [x] B11 Tank gunnery vs infantry: target class "infantry", ammo selection (HE/canister), coax use, firing rules in the contact drill. (Done 2026-10-24: threat order: infantry inside the doctrine's close range, then vehicles, then infantry; `select_infantry_round`; contact drill fires only under the weapons status)
- [x] B14 Minimal DISMOUNT/MOUNT command with hotkey (full plan actions and card in G8), so infantry is playable at once. (Done 2026-10-24: DISMOUNT/MOUNT card cell and context-menu item, hotkey U; `Command::Dismount` / `Mount`)
- [x] B15 Client display of infantry: NATO infantry symbols in `symbols.rs`, small contacts in the picture, roster and status card, AAR, database entries. (Done 2026-10-24: APP-6D infantry symbols (smaller, squad echelon dot), infantry contacts, carriers show men aboard, squad status card, dismount platoon summary, AAR volleys and men hit/lost, INFANTRY database tab)
- [x] B16 Doctrine and data: infantry drills in `western-combined` and `generic-opfor` with citations (ATP 3-21.x); squad weapon data per era, sourced. (Done 2026-10-24: infantry blocks in both doctrine packs (security, react to contact, ineffective threshold, close-infantry range, spacing) with citations; dated squad weapons (M60 class to 1984, SAW from 1985))
- [x] B17 BMP-1 class IFV (from I1) so Cold War scenarios have dismounts; duel harness re-run. (Done 2026-10-24: `bmp1` with 73 mm HEAT/HE-FRAG and a manually guided missile; duels: its missile defeats an M1 side-on, Ph 0.94 at 1 km, 0.53 at 2 km, and not the M1 or T-72A front)
- [x] B18 Replay/save versioning for the grown entity model (old replays load or are rejected cleanly, as decided in Z6). (Done 2026-10-24: `sim::SIM_VERSION`, `Replay.sim_version`; `Replay::from_ron` rejects another version with "replay from sim version N; this build is M")
- Exit (met 2026-10-24; golden hash unchanged, no behaviour change without squads): IFV platoon dismounts and remounts by player command; tank vs infantry and infantry vs infantry unit tests; infantry detection CSV; golden hash updated deliberately.

- Deferred from M8b-a (2026-10-24), small: ~~squads ignore plans~~ and ~~a `PlatoonMove` to a mounted dismount platoon~~ (both done with G8), no small-arms resupply, ineffective squads do not withdraw on their own, squads do not use the radio delay for their own position (they report like vehicles), no fire-team split.

## M8b-cal — Infantry calibration and era data (research 2026-10-24)
Notes, sources and proposed values: `docs/plans/M8B-CALIBRATION-NOTES.md`. §4 questions decided 2026-10-24.
- [x] B20 Re-source the lethality data: aiming error (Hitchman ORO-T-160 range trials × Rowland combat degradation), chance a hit takes a man out (Beebe & DeBakey, Hitchman), MG/rifle ratio; `estimate` → `low` where the sources support it. Data only (notes §1). Decided 2026-10-24 (calibration Q1): keep the current lethality (lethal side) for now; raise the 0.6 hit-out value to `low` with citations; revisit after B25. Done 2026-10-24: hit-out value and rifle aiming error `low` with Hitchman, Beebe & DeBakey and Rowland; values unchanged
- [x] B21 Era data to 2005: dated Blue rifle row with optics (6 → 5 mrad from 2003), Blue PVS-14 and aiming laser, Red 1PN58-class night sight; no thermal weapon sights before 2006. Data only (notes §3). Decided 2026-10-24: B21–B23 go in one step (shared per-squad dated fields); values entered as `low`/`estimate` with "verify against the PDF" notes, not blocked on the primary PDFs
- [x] B22 Body armour per squad, by date: chance a bullet hit takes a man out (Blue 0.6 → 0.52 from 2004) and HE exposure for fragment vests. Small model change (notes §3). Decided 2026-10-24: B21–B23 go in one step (shared per-squad dated fields); values entered as `low`/`estimate` with "verify against the PDF" notes, not blocked on the primary PDFs
- [x] B23 Night aiming: small-arms aiming error grows at night without an aiming aid (×1.6) and less with goggles and an infrared laser (×1.1). Small model change (notes §3). Decided 2026-10-24: B21–B23 go in one step (shared per-squad dated fields); values entered as `low`/`estimate` with "verify against the PDF" notes, not blocked on the primary PDFs. Done 2026-10-24 with B21 and B22: `SquadDef.body_armour`/`aiming_aids`, `night_aiming_factor`; V5 1.43× by day, 3.0× at night. Open: AN/PAQ-4-class aiming lights before 2002 (issue dates not in the sources)
- [x] B24 Infantry detection timing: camouflage factor for halted and dug-in squads (D1, golden hash unaffected); sector search factor for narrow-field sights (D2, model-wide: re-run the detection calibration and balance batches, golden hash changes) (notes §2). Decided 2026-10-24: D1 may go in early; D2 is its own model-wide step before M8f1, tuned against the Phase 0 detection targets rather than a raw 9×. D1 done 2026-10-24: `camouflage` (halted ×0.8, dug in ×0.5, optical and night channel); dug-in squads found 2–4× more slowly by optics, thermal unchanged (notes §2.4).. D2 done 2026-10-28: `field_of_view_deg` per sight, `search_sector_deg` 60; first detection at fov / sector of the in-view rate, the crew's best sight counting; tanks in the open unchanged at 1-2 km, squads found 2-8× more slowly (notes §2.5); golden hash unchanged, `SIM_VERSION` 3, batch: Blue wins 86/96 (90)
- [ ] B25 Validation harness for infantry: targets V1–V5 (formula test against Hitchman, rounds per casualty, MG/rifle ratio, share of losses from small arms with artillery, 2005 against 1990 exchange ratio) (notes §1.3). Must run before the M8b-b anti-tank teams are tuned, and the lethality call (calibration Q1) is made from its results. 2026-10-24: `tanks-headless firefight` and men lost by cause in `run`; V1–V3 pass (notes §1.4); V4 waits on a scenario with fires (2026-10-29: AI dismounts exist now; `m8b-dismounts` has no artillery, so all losses are small arms); V5 passes at 1.43× by day (notes §1.4)

## M8b-b — Anti-tank teams
Plan: `docs/plans/M8B-AT-TEAMS.md`. Agreed 2026-10-24, with all 12 recommendations in §9 accepted, and calibrated against public data (§12: RPG-7 hit tables, Grozny and Iraq damage, Sagger and Javelin combat hit rates). Work follows §10; validation targets A1–A10 are in §11. Before the data commit, check the open items at the end of §12.
- [x] B2 ATGM teams on the existing guided-round model — §13.2. **Done 2026-10-28**: squad types `at_team_b` (Dragon, Dragon II, Javelin class) and `at_team_r` (Fagot, 9M111M, Kornet class); missiles through `gunnery::resolve`; operator in the loop (a pinned or lost gunner's command-guided missile misses; fire-and-forget immune); top attack
- [x] B6 AI preference for ATGM range — §13.1 M7b. **Done 2026-10-28**: `prefer_beyond_m` on loadout entries (TOW and SK-5 beyond 2 km, gun-launched missiles beyond 2.5 km; the gun inside it); threat order puts squads seen launching and identified missile teams first; HE at missile posts beyond coax reach
- [x] B9 Unguided short-range launchers (RPG-7 class): short range, hold-fire-until-close, side/rear-weighted hit chance, back-blast reveals the shooter. **Done 2026-10-28**: the side/rear weighting is geometric (ambush holds on a front it cannot defeat); range estimation through the rocket's drop fitted to the published tables; launch cue plus a 3 m launch cloud
- [x] B12 Close-in vulnerability: tank damage tables for short-range side/rear/top hits (a top-armour value stays M9 T2 for dedicated top-attack). **Done 2026-10-28**: `armour.top` per vehicle (estimate), top face for plunging fire over 20 deg and top-attack missiles, `behind_armour` factor on light rockets (PG-7V about 3.4 side hits to destroy a T-72), tandem warheads
- [x] B19 Anti-tank team data (RPG, ATGM per era, sourced) and ambush doctrine in `generic-opfor`. **Done 2026-10-28**: 13 rounds, dated launchers on both rifle squads, `ambush` blocks in both doctrine packs
- Exit (met 2026-10-28): A10 RPG team in a house kills or disables a passing tank from the flank in 13/16 seeds (crew unaware, see below); per-pairing unit tests; balance batch (DESIGN.md §13.1 M8b-b). Tech demo `m8b-ambush`.
- Deferred by the plan (§9 #7, #10, #12):
  - ~~AT teams moving after firing (F11)~~ done 2026-10-29 (shoot and move, M8f1);
  - per-shot crosswind on rockets (ENG);
  - active protection (Drozd/Arena/Trophy class) for scenarios after 2005.
- Deferred or open after M8b-b (2026-10-28):
  - [ ] B26 (2026-10-28, after B33 and the rifle-hold fix: alert crew 3/16; test `an_alert_crew_still_meets_the_house_ambush_often`. Next levers: clutter of many houses in a village, B34 hand-off) With its weapons free, a tank finds a squad hidden in a house at 350-450 m within about 15 s and clears it with HE before the ambush is sprung (A10 then 1/16). Re-check A10 with the crew alert once B24 D2 (search time with narrow-field sights) is in; the test scripts an unaware crew until then. 2026-10-28, after D2: unchanged (alert crew 1/32): the commander's unaided view finds the window at 450 m in about 6 s; see B33
  - [ ] B27 Check against primary copies: Isby's RPG-7 table (only a forum transcription seen), the 9M111M service date (1991 is an estimate), the AN/TAS-5 Dragon night tracker date (1981 estimate)
  - [ ] B28 Metis class (9K115) team not modelled (Fagot covers the Red medium missile); RPG-29 class not modelled
  - [ ] B29 Reactive armour on turret roofs (Kontakt-1 roof bricks, Kontakt-5) not modelled: top hits never meet ERA
  - [ ] B30 Operator in the loop applies to squad missiles only; a suppressed vehicle missile gunner is not checked
  - [ ] B31 A sprung team also fires at a front it cannot defeat (best margin): real gunners do not know the margin, but a "no shot below margin x" rule could save rounds
  - [ ] B32 Minimum arming distance of rockets (2-5 m) not modelled (no fight is that close)
  - [x] B33 **Done 2026-10-28** (`InfantryModel.camouflage_in_building` 0.5, optical and night channels). Re-checking A10 with an alert crew found the bigger cause: an ambush squad fired its rifles at the tank from 450 m and gave itself away; squads with anti-armour rounds left now hold small arms at vehicles until sprung (infantry targets unchanged). A10 alert crew: 1/16 → 3/16, unaware crew 13/16 unchanged; the tank still sees the lone house first (commander's eye at 200-450 m; thermal not decisive: ×0.25 on thermal changes nothing). Original text: Concealment of squads in buildings: men fire from back in the room (FM 3-06.11), but a squad in a building has camouflage 1.0, so the commander's unaided view resolves its window at 450 m in about 6 s (notes §2.5). A camouflage factor for `in_building` on optical and night channels, as D1 for dug-in squads; then re-check A10 with an alert crew (B26)
  - [x] B35 (2026-10-29) Client ETA and the draft route line do not use the built-up avoidance rasters, so a tank platoon's ETA through a village is shorter than the route it will drive; expose `sim::builtup` to the client planner. **Done 2026-11-23**: `Sim::planning_speed` and `PlatoonView.unsupported`; plan ETAs follow each leg's BUILT-UP setting, the ghost order time uses the same raster (its line stays straight, as draft lines do); test `eta_legs_go_round_built_up_ground_like_the_sim`
  - [x] B36 (2026-10-29) An AMBUSHED branch is carried out at once; other branch conditions met during a contact drill still wait until the drill goes quiet (existing semantics). Decide whether every branch should interrupt the drill. **Done 2026-11-29** (decided by the user, DESIGN.md §14 #41): every branch cuts the contact drill short, with a `branch_grace_s` of no contact halts; troop drills finish first. Tests `plans.rs` `a_contact_branch_leaves_at_once_under_the_default_drill`, `m8g.rs` `a_branch_during_a_mount_waits_for_the_squads`, `a_branch_during_a_dismount_waits_for_the_ramp_drill`
  - [ ] B37 (2026-10-29) Commander attack: squads take the objective's near edge only (decision #6); no remount after consolidation, no clearing beyond the edge
  - [x] B34 Target hand-off: a contact already in the side's picture could be searched for without the D2 penalty by other crews (TC 3-20.31 fire commands, platoon fire distribution); today each crew searches on its own. **Done 2026-12-06** with T7: cueing within the reporting platoon in every era

## M8c — Logistics
**Finished 2026-11-04 (release 0.1.3):** slices 1–9 of `docs/plans/M8C-LOGISTICS.md` §5 are done: supply points, LOGPACs, battery resupply, tailgate trucks (PR #5, plan `M8C-TAILGATE-TRUCKS.md`), recovery (plan `M8C-RECOVERY.md`, §8 defaults accepted by the user 2026-11-04), commander AI resupply and the exit scenario `m8c-long-defence`. Open follow-ups: C1 (client), C5, C6, C7.
- [ ] C1 Vehicle ammunition and fuel resupply; supply point or trucks — §11, §13.1 M7b. Plan: `docs/plans/M8C-LOGISTICS.md`. **In progress 2026-10-21**: slices 1–4 done (data `logistics.ron`, scenario `supply_points`, `Command::Resupply` service-station resupply with stock accounting, re-arm events (C4), tests `m8c.rs`; client 2026-10-24: supply point symbol, RESUPPLY card button (R), resupply stage on the platoon/vehicle cards, supply point placement in the scenario editor); client 2026-11-23: radio `AT <SP>, TAKING ON SUPPLIES` (`PlatoonReport::AtSupplyPoint`), roster `AMMO LOW` / `FUEL LOW` at the doctrine's resupply thresholds (choosing a point other than the nearest was already in the RESUPPLY source list); still open: re-arm events in the editor; tailgate trucks (slice 6) **done 2026-10-31** (`docs/plans/M8C-TAILGATE-TRUCKS.md`: support class, four trucks, cargo, `Command::Tailgate`, trucks last as targets and outside victory, withdraw under fire, client source choice and cards; tests `m8c.rs`); next: C2 recovery (slice 7)
- [x] C2 Recovery of immobilised vehicles — §11, §13.2. (Done 2026-11-04: plan `docs/plans/M8C-RECOVERY.md`, defaults of §8 built and accepted; recovery class, M88A1 / BREM-1, `Command::Recover`, tow bar, repair at the collection point; RECOVER on O; tests `m8c.rs`)
- [ ] C6 (2026-11-04, slice 7 follow-ups) Recovery: a UMCP scenario item with editor placement (plan M8C-RECOVERY §8 #2); repair of firepower kills (§8 #5); a share of mobility kills beyond unit repair (§8 #4); like-vehicle towing (a tank tows a tank); withdraw-under-fire SOP if play shows recovery vehicles driving into kill zones (§5); a recovery vehicle's own pintle MG; a card cell for RECOVER when the card is reorganised (hotkey O and the ORDERS menu for now); M88A2-class (1997) for the 2000s scenarios
- [x] C3 Battery ammunition resupply, reload and relocation — §13.1 M7d. (Done 2026-10-31: restock from the trains below a threshold of the basic load, survivability moves after a number of missions, data in `fires.ron`; plan M8C §2, tests `m7d.rs`. Battery fields in the scenario editor (`resupplies`) not done: plain RON)
- [ ] C5 (2026-10-31, slice 6 follow-ups) Supply trucks: refill at a supply point (`Command::Refill`, plan M8C-TAILGATE-TRUCKS §8 #4, deferred); ~~hide fighting orders (BATTLE POS, ENGAGE, AMMO, WEAPONS) on a truck platoon's card~~ (done 2026-11-23, also for recovery vehicles; context menu entries disabled); cargo editing in the scenario editor (plain RON `cargo` on the unit for now); a truck's own fuel is not refilled
- [x] C4 Scenario re-arm events — 2026-10-23: `ScenarioDef.logistics` (rearm / refuel fraction per platoon, battery rounds) applied at their time as generated `Command::Logpac`; tests `m8c.rs`. Editing events in the scenario editor is not done (plain RON for now)
- Note: no hard dependency on infantry (trucks and recovery vehicles are vehicles); placed here by priority and could move earlier.
- [x] C7 (2026-11-04) Scenario editor: `ammo_fraction` / `fuel_fraction` per unit (plain RON for now). **Done 2026-11-23**: AMMO and FUEL rows on the UNITS page for the selected vehicle, 10 % steps, FULL = no override; guide table updated. (The guide's Infantry figures from the slice 9 note: done 2026-11-04, figures from `i-dismount`)
- Exit: a long scenario where ammunition decides the outcome; stock accounting tests. (Met 2026-11-04: `m8c-long-defence`, DESIGN.md §13.1 slice 9; stock accounting tests in `m8c.rs`. C1 stays open for its client follow-ups.)

## PT — Newcomer playtest findings (2026-11-06, version 0.1.3)
Evidence and context: `docs/PLAYTEST-2026-11-06.md`. Worked through 2026-11-06, regression tests in `crates/sim/tests/playtest.rs`, `m8c.rs` and the client's `planedit` tests. Still open: the unticked items below.

**PT-A — Quick client fixes (suggested next)**
- [x] **PT1** Input leaks through the UI to the map: the wheel over any panel zooms, and arrow keys pan while navigating a list, a context menu or the AAR timeline. `MapScreen::camera` runs unconditionally (`mapscreen.rs:541`, `:623`)
- [x] **PT2** Esc never deselects, contrary to the guide (pending click, tool, timing, then selection): with a selection and no tool it opens the screen menu. `Game::esc_in_use` ignores selection and timing (`game.rs:409`)
- [x] **PT3** `KILLS` on the selection panel is not cumulative (7 → 0 → 2 in LONG DEFENCE): it counts destroyed contacts still in the picture (`game.rs:3131`)
- [x] **PT4** The LOS height profile is drawn under the radio panel and is almost unreadable (`game.rs:2046`)
- [x] **PT5** Status card lists out-of-service rounds (`APFSDS 0 · APFSDS 24`; `sim/src/lib.rs:252` stocks them at 0), and two types share one label
- [x] **PT6** Text and layout: `1 CASUALTIES` plural (`game.rs:3782`); `…` missing from the font, so truncated titles end in `?` (`menu.rs:425`); AAR `HITS BY RANGE` clipped at the panel edge; FIRE SUPPORT status overflows its box; `MOVING -0 M`; radio wraps early and leaves a lone word

**PT-B — Newcomer experience**
- [x] PT7 Draw scenario objectives on the game map (the editor does; HASTY ATTACK has at least five built-up patches and nothing marks the target)
- [x] PT8 Radio scrollback: wheel over the panel scrolls by message; a click on a line with a grid centres the map
- [x] PT9 Open each scenario centred on the player's force, within the area free of panels: in M1 - MOVEMENT no own unit is visible at start, HASTY ATTACK is nearly as bad
- [x] PT10 AUTO-PAUSE: the top bar shows why; contact and fire stop the clock only after 60 s without one; enemy losses no longer count as a LOSS (they did: no side check). With CONTACT, LOSS (the guide's advice) LONG DEFENCE took 10 resumes from 05:36:24 to 05:40:14 at X8
- [x] PT11 Scenario list: open on the tutorial and put it first, sort consistently (years are out of order today). Difficulty labels are I4
- [x] PT12 Briefing: `HOLD <objective>` shown for attack missions (`menu.rs:582`); squads shown as `UNKNOWN`, which also reveals Red's strength (`menu.rs:93`)
- [x] PT13 Consistent order UI: the resupply source list ignores number keys and shows no hints; RECOVER has no card button and is missing from F7 help
- [x] PT14 GO/NO-GO layer legend (green, red hatching, amber are unexplained)
- [x] PT15 Map clarity. Done: labels step clear of each other, group roster rows, heading ticks, viewshed observer marker, LOS label, editor default stock, and (2026-11-06) a HIDE button that folds the selection panel to one line, so the map under it takes clicks
- [x] PT16 Plan draft starts from the old route, including a break-contact destination, with no clear way to start fresh
- [x] PT17 Radio `n EXPOSED` includes tanks the roster shows as `MASKED`, which need a different fix; platoon reads `HALTED` after resupply instead of `SET IN BP`
- [x] PT18 Key taps shorter than a frame now also read raylib's key queue (not reproduced under load: **check** on slow hardware). Open **check**: a right click on a checkpoint once opened no menu, not reproduced. Hand-checked 2026-11-29 (user)

**PT-C — Order safety**
- [x] PT19 Refuse or clamp move destinations outside the map, including group moves whose kept offsets push a platoon off the edge. Today the X is drawn in the void and the platoon stays `MOVING` at the edge indefinitely. Also check break contact and plan checkpoints

**PT-D — Sim and balance (doctrine citation, hash update, duel and batch re-run)**
- [x] PT20 Crews fixate on a target they cannot penetrate: 1-2 and 1-4 fired at immobilised 221 for about 139 s at 2.6–2.7 km, 35 of Blue's 58 rounds at that tank, nearly all non-penetrating, while others closed. Penetration is deterministic for a fixed geometry and `choose_target` keeps the current target (`gunnery.rs:597`). Prefer another target after repeated no-effect hits; rank immobilised targets below mobile ones. Find out why `duel` shows P(pen|hit) = 1.0 at 3 km for this pairing
- [x] PT21 Tailgate serves by callsign, not need: 1-1 went from 5 to 36 rounds while 1-4 sat at 1–2. Serve the emptiest first, or share out evenly
- [x] PT22 Objective taken without a fight. Confirmed on seeds 1-3: Red fell back to an alternate 830 m out with no view of the village and never returned. **Done 2026-11-06** (DESIGN.md §14 #39): `Mission::Defend.counterattack` (doctrine `counterattack_*`), HASTY ATTACK's alternate moved to the south wood edge, which sees the village. Seeds 1-8, AI Blue: 8/8 Blue, all by destroying Red, none by an uncontested seizure (before, seeds 1-4: 3 of 4 seized), Blue lost 3-4 of 11 (2-3). Red's missing tracks under fire are the woods, not a detection fault: pairs under 450 m with a clear ground line have vegetation transmittance near 0
- [x] PT23 **Checked by hand 2026-11-29 (user).** The 1990 variants may not get harder. Seeds 1-4 with AI Blue (2026-11-06): HOLD THE VILLAGE, MIXED FORCE, FOG AT DAWN, NIGHT ATTACK and FIRE SUPPORT all end with Blue losing 0-0.2 and Red losing 7 of 9. Blue was AI-run and each variant takes away something a player relies on, so try them by hand before changing anything
- [x] PT24 **Checked by hand 2026-11-29 (user)** (guide now says dismount about 1 km out) Squads made about 3 km/h at best and two lagged at about 1.4 km/h, not on line: dismounted 1.9 km out they barely reach the village in the 40 minutes of CLEARING THE VILLAGE. Is the lag right? Otherwise give a dismount distance in the guide
- [x] PT25 Battle positions: about 50 m is by design (`position::assign` relaxes spacing down to 35 % to keep good spots); the guide says so. Break contact with nothing seen now fires no smoke and names no threat; column/travel for the withdrawal stays

**PT-E — Guide and names**
- [x] PT26 Refresh the user guide: version 0.1.1 and October on the cover, two maps (now three), "six scenarios", first-battle figures (contact 06:10 on the north road, 19 rounds, 16 hits, 9 kills; the playtest got 06:06 from the north-east, 58, 51, 7), GO/NO-GO description, editor key table missing `I` and `S`; warn that clicking an already selected platoon recentres the map (step 2 of the first battle)
- [x] PT27 Real vehicle names in player text (2026-11-06: fictional names everywhere; superseded 2026-12-06 by §14 #43, real designations everywhere)
- [x] PT29 Should penetration scatter? **Decided 2026-11-06: no, it stays a hard threshold.** No usable public source for shot-to-shot spread on tank armour: the Lanz-Odermatt error figures (about 5 %, over 14 % in a later check) are model against test, not scatter; V50 work shows a mixed zone, but the one figure found is about 5 m/s for simple steel plate. PT20 already stops the waste. Revisit if a source turns up
- [x] PT30 **Done 2026-11-06**: NO EFFECT setting, per leg and for the platoon now (`ShiftFire`: SHIFT FIRE by default, STAY ON), under ON CONTACT. No branch condition: it is not an event. Immobilised targets are not ranked lower (one that can still shoot is still a threat; crews cannot tell a mobility kill from a halt)
- [x] PT31 **Done 2026-11-06**: a supply point calls the emptiest gun forward first; a vehicle called keeps its station, so nothing swaps mid-service
- [x] PT32 Guide screenshots retaken 2026-11-07 for start-up framing, radio, legend, briefing and the scenario list. The shot scripts no longer rely on a platoon being selected at start; pins and crops checked on every figure
- [x] PT28 Hand-checked 2026-11-29 (user). The list was: RECOVER (`O`), tank smoke rounds, engine smoke, contingency firing, branches, night and fog in the client, MARKET TOWN and the delay scenarios, terrain editor save, GL 2.1 build, fullscreen, edge pan

## M8d — Engineers and obstacles
Plan: `docs/plans/M8D-ENGINEERS.md` (agreed 2026-11-24, DESIGN.md §14 #40). **Done 2026-11-24 except D4** (DESIGN.md §13.1 M8d).
- [x] D1 Obstacles (ditch, wire, traps, abatis) as map features with run-time passage cost — §11, TERRAIN.md §5.7. Done 2026-11-24: a scenario layer per side (decision #1), stops and slows in physics, per-side planning rasters, sighting, react-to-obstacle drill
- [x] D2 Minefields, mine plough/roller, breaching drill — §13.2. Done 2026-11-24: FM 20-32 encounter model, plough and roller kits, engineer hand breach, lanes, ON OBSTACLE and OBSTACLE branch
- [x] D3 Explicit bridges with MLC, fords, demolition; AI treats as chokepoints — TERRAIN.md §5.2, decision #11. Done 2026-11-24 (bridges with classes, authored classes, demolitions; the drill re-plans round a blown bridge). Fords and the rest: D7-D9
- [ ] D4 Building damage → rubble; tanks pushing through light walls (uses H8; narrow streets moved to H10) — TERRAIN.md §5.4, §13.1 M6. **Not attempted in M8d** (decision #6 made it the last slice, conditional on the LOS height overlay costing under 10 % on the Z5 benchmark; the overlay was not built or measured). Next step: prototype the runtime height overlay on `Ground`, run `tanks-headless bench`, then decide
- [x] D6 Editor placement of obstacles and mines. Done 2026-11-24: scenario editor page 5 OBST (X at each end; kind, mines, density, width), KIT row on UNITS
- [ ] D7 (2026-11-24) Fords as labelled features (depth, bottom) on the map; today a shallow river is fordable but not marked
- [ ] D8 (2026-11-24) Editors: a terrain editor bridge tool (authored class), demolitions in the scenario editor (plain RON `demolitions` for now), engineer squads breaching from inside a carrier platoon (today only a dismount platoon of engineers breaches)
- [ ] D9 (2026-11-24) Generator: bridge classes by road class (changes v1 maps: re-run the balance batch); line charges (MICLIC class), AVLB and CEV; obstacles built during the battle (decision #8); scatterable mines
- [ ] D10 (2026-11-24) AI: defending commanders site obstacles and cover them; attacking commanders plan the breach (SOSRA: support by fire, smoke, then reduce) instead of relying on the platoon drill; a blown bridge as a planned chokepoint
- Exit (met 2026-11-24): `m8d-deliberate-breach`, with and without kits (`crates/headless/tests/m8d.rs`); planner honours known obstacles and bridge classes; mobility, mine and breach tests (`crates/sim/tests/m8d.rs`, `crates/terrain/tests/bridges.rs`).

## M8e — Recon, communications
Plan: `docs/plans/M8E-RECON-COMMS.md` (decisions §7 accepted 2026-12-06, roadmap R1).
- [x] E2 Recon vehicles observe artillery bursts beyond 1.5 km — retired issue 8. **Done 2026-12-06**: line of sight within `burst_seen_m`
- [x] E3 Electronic and communications effects on reporting — §13.2. **Done 2026-12-06**: jammers, repeats, JAMMING report, JAMMED condition
- [x] E4 Code-word acknowledgement and missed transmissions — §13.1 Plans, guide ch. 20. **Done 2026-12-06** (sim; strip display in E8)
- [ ] E8 (2026-12-06) Client UI for M8e: the code-word strip with ACK counts and NO ACK, a JAMMED mark on the roster, DATABASE rows for radios and jammers, scenario editor rows for jammers, guide section. Radio text and the JAMMED branch item are done
- [ ] E9 (2026-12-06) Jamming follow-ups: direction finding on emitters, jammers as targetable vehicles
- E5 and E6 form M8e2 (roadmap R2); E7 moved to M8f2 (roadmap R3).
- [x] E5 Misidentification and fratricide — §13.1 M2, guide glossary (M8e2). **Done 2026-12-06** as a realism option (DESIGN.md §13.1 M8e2, §14 #45)
- [x] E6 Era-dependent own-position lag — §13.1 M2 (M8e2). **Done 2026-12-06** as a realism option
- [ ] E10 (2026-12-06) M8e2 follow-ups: realism options in the OPTIONS screen and the scenario editor (QUICK BATTLE only today), a guide section, AAR marking of friendly-fire hits, IFF/thermal beacons for the 2010s, fratricide by artillery called on false contacts (it happens, not yet counted)
- [ ] E7 Recon handles contact by calling fire or reporting a bypass — §13.1 Phase 2 (M8f2)
- Exit (met 2026-12-06 for the sim): `crates/sim/tests/m8e.rs`; DESIGN.md §13.1 M8e.

## M8f1 / M8f2 — Commander AI and fire-support AI
M8f1 (right after infantry, kept small so infantry is playable): F11, F5, plus B13 as the exit scenario. Plan: `docs/plans/M8F1-INFANTRY-AI.md`, decisions agreed 2026-10-28 (§7: ON AMBUSH and BUILT-UP leg settings and an AMBUSHED branch condition; tank-only platoons always avoid built-up ground unless a leg says ENTER; B33 factor 0.5). M8f2 (after M8c–e): F1, F2, F3, F4, F6, F7, F8, F10. F9 is tracked as Z4.
- [x] F11 Reaction to infantry contacts: tanks use HE/coax and reverse out of close ambush, platoon avoids buildings without dismounted support, IFVs dismount at the right time — new. **Done 2026-10-29**: ON AMBUSH SOP (REVERSE OUT default, DRIVE THROUGH, HALT) and AMBUSHED branch condition; tank-only platoons always route round built-up ground unless BUILT-UP ENTER or squads are near; commander IFVs dismount at doctrine distances (attack: overwatch, then consolidate; defend: squads into covering houses, mount before displacing); DESIGN.md §13.1 M8f1, §14 #34
- [ ] F1 Re-planning and COA choice (HTN/utility), HTN method library — §13.1 M5, M4, Phase 2
- [ ] F2 OPFOR use of plans — §13.1 Plans, Phase 2
- [x] F3 Blue auto-commander option in the UI — §13.1 M5, Phase 2, content. **Done 2026-12-06**: AUTO (F9) in the game's top bar when the scenario has a plan for the player's side; `Command::AutoCommander` (logged, replays); replays record the sides the player held at the start
- [x] F4 Cross and depth fire patterns — §13.1 M4, Phase 2. **Done 2026-12-06**: `ai::firedist::distribute` picks depth for a column (spread along the line of fire > 2× across), frontal otherwise; a crew that cannot see its frontal target takes the cross target (ATP 3-20.15 ch. 4)
- [x] F5 AI use of buildings — §13.1 M4, M6, Phase 2. **Done 2026-10-29** (M8f1 scope: defend and the near edge in attack): `infantry::choose_buildings`, plan action OCCUPY BUILDINGS (player: OCCUPY BUILDINGS FACING...), AT teams shoot and move. Block-by-block clearing stays with H3 / M8f2
- [x] F6 Route choice around smoke clouds — §13.1 M7a. **Decided 2026-12-06: not done.** Screens are laid to move behind and through them (ATP 3-20.15: obscuration covers movement); routing round them would defeat the screen. Enemy smoke already blinds sights
- [x] F7 AI adjusting fires, counter-battery, danger-close checks — §13.1 M7d. **Done 2026-12-06** (adjust and danger close): the commander adjusts each HE mission once from the bursts its side has seen (`fire_support.adjust_min_m`, ATP 3-09.42), not danger close. Counter-battery needs enemy battery locations (radar): F13
- [x] F8 Hide positions, skyline/military-crest scoring — §13.1 M4. **Done 2026-12-06** (hide positions): defend tasks wait turret-down `hide_back_m` behind the battle position and move up when a contact is within `hide_until_m` or they are fired on; straight to the alternate if the primary is already inside the displacement trigger (ATP 3-20.15 ch. 5; FM 100-2-1 ch. 6). Skyline scoring stays with the BP finder (`ai::position`)
- [x] F10 Fire-on-the-move doctrine differences — §13.1 M3. **Covered 2026-12-06** by existing mechanics: per-vehicle `moving_error_mrad` by fire-control date and the doctrine's `halt_on_contact` (Western halts, OPFOR fires on the move)
- [ ] F13 (2026-12-06) Counter-battery: enemy batteries located by weapon-locating radar (dated data), counter-fire by the commander AI
- [ ] F12 (2026-10-29) Tanks in a town: move in column with sections overwatching intersections, block-by-block clearing with squads (TERRAIN.md §5.4 AI; plan M8H1B §7 #4 deferred; with B37)
- [x] B13 Ambush test scenario: dismounted ATGM/RPG teams in a village vs a tank platoon with and without dismounted support; first infantry scenario (feeds I2). Needs F11, G8 and G9; exit of M8f1/M8g1. **Done 2026-10-29**: tech demo `m8f-ambush`; `crates/headless/tests/b13.rs` (16 seeds, ignored by default): alone 21 tanks lost (13/16 runs), ambushed 15/16; supported 6 (6/16), 0/16
- Exit (M8f1) (met 2026-10-29, see DESIGN.md §13.1 M8f1): B13 plays with assertions; scripted AI scenario tests with explicit assertions; balance batches across seeds; no hidden-information leaks. Exit (M8f2): same for the remaining items.

## M8g1 / M8g2 — Plans and control UX
M8g1 (with M8f1): G8 and G9. M8g2: G1–G7 after M8f2.
- [x] G8 Plan actions MOUNT/DISMOUNT and infantry orders in the command card, with hotkeys and tooltips (builds on B14). **Done 2026-10-28**: plans run for dismount platoons (legs on foot, on line); CP actions DISMOUNT (U) and MOUNT (K) for carrier platoons and OCCUPY BUILDING (O) for dismount platoons, the plan holding until the drill is over (timeout 300 s); vehicle-only actions are not offered to squads; a move or plan given to a dismount platoon while its squads ride starts once they are out (DISMOUNT no longer clears it; MOUNT, from the card or a plan, ends it); card cell B is OCCUPY BLDG (click a building) when squads are selected; `SIM_VERSION` 4; tests `m8g.rs`
- [x] G9 Scenario editor placement of infantry and teams (part of J5). **Done 2026-10-28**: SQUAD row on the UNITS page (types in service at the side's year); I places one: on a carrier of the side under the cursor it rides in it (seats checked), elsewhere on the ground in a squad platoon of three; squads drawn with infantry symbols, carriers with the men aboard (`1-1 +6`), a selected carrier lists its squads and seats; deleting a carrier removes its squads; the problem list checks squad types, carriers and seats as the sim does (the shipped M8b scenarios no longer show UNKNOWN VEHICLE)
- [ ] G1 Phase-line-driven plans on top of the plan model — §13.2
- [ ] G2 Plans for several platoons at once — §13.1 UX pass, Plans
- [ ] G3 Single-vehicle plans — §13.1 Plans
- [ ] G4 Nested condition logic; combine conditions from the menu — §13.1 Plans
- [ ] G5 Plan templates/playbook; execution-matrix screen — §13.1 Plans
- [ ] G6 Separate catch-up speed; night/visibility default speeds — §13.1 Move speed
- [ ] G7 Natural-language order entry as a front-end to existing commands (optional) — §9.5
- Note: `QueueOrder` stays in the sim (AI use, old replays); the client does not issue it.

## M8h2 — Real-world import, generator, seasons
(Urban terrain moved to M8h1a/M8h1b.)
- [ ] H1 Real-world import: DEM (GeoTIFF) + OSM → authoring package; optional GDAL feature — TERRAIN.md §7
- [ ] H2 Generator: stage 4 stamps, stage 7 validation, lakes, hedgerows, rail, tuned micro-relief — §13.1 M0.5, TERRAIN.md §9
- [ ] H4 Baker: tiled/incremental bake, `veg_density`/`canopy_height` rasters; HPA* if large maps need it — §13.1 M0.5, M1
- [ ] H5 Seasons: water level, frozen rivers; season-dependent daylight — TERRAIN.md §5.2, §13.1 M2
- [ ] H6 Performance targets check (12×12 km generate+bake < 60 s on 2013 4-core; incremental re-bake < 1 s; < 500 MB at 16×16 km) — TERRAIN.md §8
- Exit: an imported real map plays a scenario; bake determinism tests; bump `BAKER_VERSION` when baked output changes.

## M8i — Content and scenarios
Run alongside the capability phases: each phase ends with at least one scenario that exercises it.
- [x] I1 Vehicles: T-64/T-80 classes (BMP-1 moved to B17), early-1980s Red and Blue recon, modern recon — §13.1 M7e (data only, sourced, duel harness re-run). **Done 2026-10-24**: `t64b` (T-64B/BV, 1976–95), `t80b` (T-80B/BV, 1978-), `brdm2` (BRDM-2), `m3_bradley` (M3 CFV, 1983-, M3A3 sensors from 2000), `brm3k` (BRM-3K, 1995-); rounds `atgm_kobra`, `api_145`. Not wired into any scenario. Limits: no wheeled running gear (the BRDM-2 uses the tracked going model), no radar sensor (BRM-3K), armour not dated (M3A2 appliqué)
- [ ] I2 Scenarios for dismounts, engineers, logistics once those exist; more on `demo` and `uplands`
- [ ] I3 Mutual-engagement duel mode — §13.1 M7e
- [x] I4 Campaign ordering and difficulty labels in the scenario list — §13.1 M7e. **Done 2026-12-06**: `ScenarioDef.campaign` (order, TRAINING / STANDARD / HARD from the AI batches and hand play); the list is numbered in campaign order, the tutorial first
- [ ] I5 Database: filter by scenario date, side-by-side comparison, silhouettes — §13.1 database
- [ ] I6 National doctrine packs as mods (never code branches) — decision #5
- [ ] I10 (2026-10-29) `m8h-town` balance: AI against AI Blue wins 8/8 (Blue loses 2–6 of 10); the Red commander attack never wins against a prepared defence, here or in the v1 set. Re-run after F1/F12 and tune then (plan M8H1B §7a)
- [x] I8 Re-check `demo` scenario balance (Z1). **Done 2026-10-21**: M8a predates the M7e tuning, so it is not the cause. `mod-fog-meeting` is unchanged since tuning (its 1/7 at seed 3 was already there; the "2–5 lost" note was approximate). `mod-dusk-attack` moved from 19:30 in June to 17:30 on 3 October after the batch (9704297, dusk during the fight): at the old time today's build gives Blue 4/4 wins with 2–5 lost, at the new time 3/4 (seed 2 Red at the time limit, seed 1 with 0 lost). Retuning the dusk scenario is a design call: see I9. 16-seed baseline (`out/b16-*.csv`, not committed): Blue wins 11/16 dusk, 14/16 fog, 15–16/16 the rest
- [x] I9 Decided 2026-10-24: `mod-dusk-attack` keeps its harder dusk balance (Blue's passive AI wins 11/16); the briefing says it is a hard scenario. Re-run `run --summary` seeds 1–4 after any later change

## M8j — Shell, editors, AAR, accessibility
- [x] J1 Menus: new map from a recipe, new blank scenario, map preview in select screens — §13.1 shell. **Done 2026-12-06**: the terrain editor list offers NEW MAP per recipe with the first free seed (generated and baked on open); the scenario editor list starts with NEW SCENARIO (blank, demo map, both doctrine packs, 45 min); select screens already show map previews (QB)
- [x] J2 Campaign/scenario progress — §13.1 shell. **Done 2026-12-06**: `progress.ron` next to the options file records WON / PLAYED per authored scenario (quick battles are not recorded); shown in the list
- [x] J3 Key rebinding, UI scaling, colour-blind-safe check — §11 accessibility. **Done 2026-12-06**: OPTIONS UI SCALE 75–200 % (one scale matrix per frame, layout on the scaled screen); key rebinding as `key.<game key> = <your key>` lines in the options file, buttons and tooltips show the rebound key; a colour-vision test (Viénot 1999 protan/deutan, tritan approximation) keeps friendly, hostile and selection apart and above 4.5:1 against the background. An in-game rebinding screen is not built (J15)
- [ ] J15 (2026-12-06) In-game key rebinding screen (today: the options file)
- [x] J4 Audio (none yet): radio clicks, squelch, distant fire, volume option — §10.5. **Done 2026-12-06**: sounds synthesised at start-up (`client::sfx`: radio squelch and click, tank gun, artillery burst, small arms, UI tick; no recorded assets), heard from the map centre with distance falloff, at most two of a kind per frame; bursts only those in the side's picture; OPTIONS SOUND 0–100 %. raylib's audio module is now built on every platform (miniaudio loads the system backend at run time)
- [x] J5 Scenario editor: weather / date / time / wind / latitude / moon, fire support batteries per side, victory conditions (editor pages UNITS, TIME / WX, FIRES, VICTORY); graphics and contingencies edited after placement in the game (move / resize / turn a graphic, re-time / re-attach / cancel a contingency) — §13.1 scenario editor completion, §14 #28
- [ ] J11 Weather changing during a scenario (needs a sim weather timeline; then a schedule in the editor) — split from J5, §13.1 M7c
- [ ] J12 Author commander AI plans in the scenario editor (`SideDef.ai`: tasks, missions, axes, battle positions, release on contact); still hand-edited RON — split from J5, §13.1 M6
- [ ] J14 (2026-10-29) Terrain editor: settlement polygon tool that re-fills an area with streets and blocks (`terragen::town` on a polygon; TERRAIN.md §4 urban row; plan M8H1B §7 #6 deferred); today generated streets and buildings are edited one feature at a time
- [ ] J13 Scenario editor: edit side names, objective names, briefing text and the scenario name (needs a text field widget) — found during J5
- [ ] J6 AAR: replay by re-simulation (frames are recorded live), graphics in the AAR, PL-relative report text — §13.1 M6
- [ ] J7 Localisation-ready strings — §11

## QB — Quick battle and vehicle workshop
- [ ] QB-H (2026-11-29) Hand play of QUICK BATTLE, WORKSHOP and RUN BATCH by the user before 0.1.4 (release scope rule)
Plan: `docs/plans/QB-QUICK-BATTLE-WORKSHOP.md` (agreed 2026-11-29, DESIGN.md §14 #42; target release 0.1.4 with K5). Folds in J1 (map preview), I3 (mutual duel) and the batch use of F3.
- [x] Q1 Battle generator: `battlegen` crate, `BattleParams`, `orbat.ron` per doctrine pack, placement (axis, objective, BPs, axes, units), both `AiPlan`s, briefing, `validate_scenario` in `sim-data`, `tanks-headless battle`. **Done 2026-11-29** (DESIGN.md §13.1 QB): `battlegen`, `analysis`, `tanks-headless battle`; tests on the three maps
- [x] Q2 QUICK BATTLE screen: rows, locks, randomise, battle code, map preview, SAVE AS SCENARIO, REMATCH; `Replay` embeds the generated `ScenarioDef`. **Done 2026-11-29**: setup screen with background preview, SAVE SCENARIO, REMATCH / NEW SEED / SETUP, replays with the scenario
- [x] Q3 Ammunition load configuration: `AmmoDef.gun`, stowage capacity per vehicle, `VehicleConfig`, `resolve`, WORKSHOP v1. **Done 2026-11-29**: `VehicleConfig`, `resolve`; rounds are those any vehicle with the same gun carries and the racks are the stock loads' (no new `AmmoDef.gun` or stowage fields needed); WORKSHOP screen
- [x] Q4 Modules (gun, sights, fire control, armour and ERA kits, smoke, powerpack) with sources; HISTORICAL / WHAT-IF; DATABASE modules tab; WORKSHOP v2. **Done 2026-11-29** for the M1 and T-72 families (`data/modules/`), DATABASE MODULES tab; other families: Q7
- [x] Q5 What-if tools: harness library, mutual duel (I3), workshop duel test, client batch with COMPARE and CSV. **Done 2026-11-29** except the workshop duel test (to Q7): client batch on threads, baseline compare, CSV
- [x] Q6 Arcade assists (fast reports, free time compression, full resupply, short battle) and the score summary. **Done 2026-11-29**: FAST REPORTS, FULL RESUPPLY, SHORT BATTLE (free time compression dropped: compression is already free in contact), score summary
- [ ] Q7 Later: workshop duel test against an enemy vehicle (with I3 mutual engagement), modules for the other families (T-64/T-80, Bradley, BMP), crew quality (data multipliers, Scribner et al. 1986), new map from a recipe and seed in the setup screen (J1), DELAY and wave missions

## M8k — Release and platform
- K1 first tag and K3 version string: tracked as Z3.
- K4 Release checkpoints (agreed 2026-10-31): a patch release `0.1.x` at the end of each M8 sub-phase (never mid-phase), `0.2.0` when the M8 capability phases are done (through M8f2); each release runs the checklist in `docs/DEVELOPMENT.md` Releases (balance batch, screenshots, docs pass, version bump, tag on `main`). `0.1.2` (2026-10-31) is the catch-up release for M8b, M8f1, M8g1, M8h1b and M8c C3; `0.1.3` (2026-11-04) ends M8c; the next is at the end of M8d.

- [ ] K5 (2026-11-24) Release 0.1.4 (end of M8d, plus QB Q1–Q6 by the user's choice 2026-11-29): the K4 checklist, plus the docs gaps M8d left: README status (still says no engineers or obstacles, and calls logistics half built), guide reference chapter (`40-reference.md`: ON OBSTACLE keys C then O, scenario editor page 5 and X, KIT row), glossary (obstacle kinds, lane, breach, MLC, demolition), retake the `o-breach` guide shot (the scripted pointer leaves a REPLACES PLAN hint over the lane), rebuild the guide. M8d is validated by tests and the AI-vs-AI batch only, not by hand play: under the release scope rule (DEVELOPMENT.md Releases, agreed 2026-11-24) it is out of 0.1.4 until the user has played DELIBERATE BREACH (obstacles, ON OBSTACLE, breach, lanes, demolitions, editor page 5). **2026-11-29: the user deferred the 0.1.4 release.** The hand-play gate is met (DELIBERATE BREACH played the same day). The docs items above may be done before the tag; the tag and version bump wait for the user's go-ahead. **Docs items done 2026-11-29**: README status (engineers and obstacles in, eighteen scenarios, what is still missing), guide reference (ON OBSTACLE under C, DELIBERATE BREACH in the scenario table, glossary: obstacle kinds, lane, breach, bypass, MLC, demolition, engineers, plough and roller), scenario editor page 5 OBST, X and the KIT row, ON OBSTACLE in the leg list, AMBUSHED and OBSTACLE branch conditions, the B36 branch rule; `o-breach` retaken with the pointer off the lane; guide rebuilt. Left for the tag: the K4 checklist and the version bump

## ENG — Engine, performance, fidelity (pick up when touched)
- [x] N1 Thermal crossover — §13.1 M2. Already built in M7c (`weather::thermal_factor`, `detection.ron` `thermal_crossover`, test `thermal_contrast_dips_at_crossover`); ticked 2026-10-21
- [ ] N3 Contour/layer `RenderTexture` caching per zoom band — §13.1 M0
- [ ] N4 Internal component model and spall — §13.1 M3
- [ ] N5 Raygui-style panels — §13.1 M0.5
- [ ] N8 Trees detonating HEAT prematurely (moved from D5) — TERRAIN.md §5.3
- N2 (LOS speed) and N6 (benchmarks): tracked as Z5.
- [x] N9 Round selection never reaches a gun-launched missile: in the I1 duels (1985, `t64b`/`t80b`/`t72a` vs `m1`) the three Red tanks score identically and `atgm_kobra` is never fired, as `select_round` seems to take the first in-service sabot. Check range-based choice of the missile (related to B6, which is the AI preference proper) — found 2026-10-24 (I1). **Done 2026-10-28**: selection was right once B6 gave missiles a stand-off range, but the side's doctrine open-fire range (Red 2.5 km) capped every round, so Red's missile (preferred beyond 2.5 km) could never fire. Stand-off rounds now reach vehicles out to their own range; beyond the open-fire range only they may fire (`select_round` `open_fire_m`). Duel 1985 `t64b` vs `m1`: kill within 120 s 0.73 at 3 km (T-72A class 0.30), 0.86 at 3.5 km (none before). Balance batch: only `mod-dusk-attack` moves (Blue lost 2.0 → 2.3/11, wins 13/16 unchanged); golden hash unchanged
- [x] N10 Check why a T-72A-class tank kills `m1` only ~0.81 within 120 s at 0.5 km although penetration given a hit is 1.0 (I1 duels, 1985, front aspect): likely the damage tables (non-kill penetrations), not a bug; confirm and cite — found 2026-10-24 (I1). **Done 2026-10-28**: not a bug. 400 trials at 0.5 km: every penetration that does not destroy or firepower-kill the M1 (mobility or crew, together 0.55 of hull-front and 0.25 of turret penetrations in `damage.ron`, estimates) makes its crew fire smoke grenades (self-screening drill, `smoke_when_engaged`); the screen lasts 55-60 s (`smoke.ron`, estimate), so the shooter gets 2-3 shots in 120 s instead of about 13. The duel harness doc says so. Not modelled: firing into the smoke at the last seen position of a stationary target
- [x] N11 Ammunition stowage is not dated: a vehicle whose sabot changes mid-service carries both rounds in the overlap years (`t64b`/`t80b` from 1986, `m1a1` 1988–89), overstating the newer round; give loadouts in-service dates — found 2026-10-24 (I1). **Done 2026-10-28**: `AmmoLoad.in_service` dates a stowage entry; one sabot type per period in the full number: `t64b` 14 (36 rounds), `t80b` 16 (38), `m1a1` early round to 1987, M829 class from 1988; `m1` 30 M735 class before 1983 (it carried only 12). DATABASE shows the entry dates. No scenario uses an affected year: golden hash and balance batch unchanged
- [ ] N12 (2026-10-31) Wheeled mobility model: supply trucks use the tracked model with an equivalent contact patch (plan M8C-TAILGATE-TRUCKS §8 #5); road-bound speed, bogging in soft ground, turning circle
- [ ] N7 Offline tuning of utility weights with the headless harness (possible, optional) — §9.5

## M9 — Tier 3 (speculative; data/era packs, never code branches; `estimate` + "speculative" note)
- [x] T1 Active protection (hard-kill with finite magazine, soft-kill jammers). **Done 2026-12-06** (DESIGN.md §13.1 M9 part 1): Trophy, Arena, Shtora-1 as WORKSHOP APS modules
- [x] T2 Top-attack munitions and counters. **Done 2026-12-06**: top attack existed (Javelin, B12); counter: ROOF SCREEN module (field-made cages, 2021)
- [x] T6 Multispectral camouflage and signature management. **Done 2026-12-06**: CAMOUFLAGE modules (Barracuda, Nakidka)
- [x] T7 Networked fire control (hand-off between platoons). **Done 2026-12-06**: cueing across platoons on a digital network (FBCB2, ESU TZ)
- [ ] T8 (2026-12-06) The T-90A's historical Shtora-1 in the authored 2005 scenarios, with a balance re-run of DUSK ATTACK, FOG MEETING and DELAY IN DEPTH

## AIR — Air support (manned aircraft only)
Added 2026-12-06 at the user's request. Manned attack aircraft and attack helicopters only (CLAUDE.md scope rule). Built like fire support (M7d): a side asset with dated data, requested through the picture, never a code branch per era. Needs a plan with sources (JP 3-09.3 *Close Air Support*, ATP 3-09.32 *JFIRE*, FM 3-04 *Army Aviation*, ATP 3-04.1 *Aviation Tactical Employment*; FM 100-2-1/-2 for the OPFOR) and its decisions agreed before code. **Plan drafted 2026-12-06**: `docs/plans/AIR-SUPPORT.md` (model, data, slices, decisions §12).
- [ ] AS1 Air data: fixed-wing attack aircraft (A-10A/C, Su-25, Tornado/Harrier-class) and attack helicopters (AH-1, AH-64A/D, Mi-24, Ka-50/52) with in-service dates, speeds, time on station, weapons loads; aircraft weapons as ammunition data (GAU-8 and 30 mm guns, rockets, unguided and laser-guided bombs, AGM-65 Maverick, TOW, Hellfire, 9K114 Shturm / 9M120 Ataka, Vikhr) with source and confidence
- [ ] AS2 Close air support by fixed-wing aircraft: a request through the side's net (target, mark, friendly positions), time to arrive, a run-in heading and attack pass, weapons effects through the existing gunnery and HE models, danger-close checks (ATP 3-09.32), abort; FIRE SUPPORT-style panel and context-menu request
- [ ] AS3 Attack helicopters on call: holding area, battle position behind cover, pop-up engagements with ATGMs and guns, return to rearm and refuel; a helicopter is seen and engaged like any target (mast or hover height for line of sight)
- [ ] AS4 Air defence against them: SHORAD guns and missiles (ZSU-23-4, 2K22 Tunguska, 9K35 Strela-10, M163 VADS, Stinger teams), tank and IFV guns and machine guns at helicopters; aircraft losses and aborts
- [ ] AS5 Airspace coordination: an air corridor or restricted-fire area as a graphic, artillery check-fire while aircraft are in it (JP 3-09.3)
- [ ] AS6 Commander AI use: request CAS on a defended objective in the attack and on a breakthrough in the defence; scenario air assets with times available (`SideDef`), quick-battle availability by year
- [ ] AS7 Terrain for aviation: power lines and pylons as hazards — TERRAIN.md §5.7
- [ ] AS8 Client: APP-6D fixed- and rotary-wing symbols, attack runs and helicopter battle positions on the map, DATABASE sheets, scenario editor rows, guide section; an exit scenario per kind with tests

## V2+ (out of scope until v1.x is done)
- [ ] V1 Campaign layer with persistent crews and vehicle damage
- [ ] V2 Multiplayer lockstep (sim is already deterministic)
- [ ] V4 Optional menu music

## Done
- 2026-10-21: all nine items of the retired `KNOWN-ISSUES.md` (seed mismatch, class counts, database range/ERA, dead queue UI, AAR kill credit, replay path, duplicate name, ADJUST reason, M8a doc drift), except its recon-range suggestion (now E2).
- Milestones M0–M7e, M8a (queue, reverse, going): see `DESIGN.md` §13.1.
