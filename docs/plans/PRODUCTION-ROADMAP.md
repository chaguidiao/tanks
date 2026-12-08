# Production roadmap: from 0.1.4 to 1.0

Status: **2026-12-06, agreed** (the user handed the lead to Claude: "bring the game all the way to M9, a production-quality release; take the lead, including the final art style"). This file holds the order of work and the calls made under that mandate; item detail stays in `docs/TODO.md` and the phase plans. **2026-12-08:** the user dropped 0.1.4; the next release is a major one cut after the closing pass (call 4 below is superseded for 0.1.4 and 0.2.0). Where the closing pass stands: `docs/TODO.md` "Closing pass: status at handoff".

## Calls made under the mandate (2026-12-06)

1. **Real designations** for vehicles and ammunition (DESIGN.md §14 #43). Done first.
2. **M8e plan** (`M8E-RECON-COMMS.md` §7): recommendations accepted (scope E2–E4; E5/E6 as M8e2; E7 to M8f2).
3. **Art direction** (§14 #44 when built): keep the tactical-display identity of CLAUDE.md "Visual style" and finish it as one design system rather than replacing it:
   - one palette and type scale in `style.rs`, used by every screen (no ad-hoc colours);
   - two map themes: **NIGHT OPS** (today's dark display, default) and **PAPER** (a printed 1:50 000 topographic sheet: cream ground, brown contours, green woods, black grid; for daylight screens and colour-blind players);
   - map cartography: hillshade plus hypsometric tint, cleaner roads/rivers casing, settlement fill, labelled grid at every zoom;
   - symbology: APP-6D frames with echelon and status modifiers, consistent sizes, a selection halo rather than a colour change;
   - panels: one panel chrome (title strip, hairline border), consistent spacing on an 8 px grid, UI scaling 75–200 %;
   - motion: none beyond what reports a state change (no particles), muzzle flash and impact markers as short-lived vector marks.
4. **Release numbering**: 0.1.4 at the end of M8d + QB (tag waits only for the user's push); 0.2.0 when M8 is done (through M8f2/M8g2); 0.9.0 feature-complete through M9; 1.0.0 after the production pass (stability, packaging, docs, performance on old hardware).
5. Tags and pushes are left to the user (outward-facing); commits stay on local `main`.

## Order of work

| # | Block | TODO items | Notes |
|---|---|---|---|
| R1 | M8e recon, comms | E2–E4 | plan M8E §8, slices 1–7 |
| R2 | M8e2 identification | E5, E6 | own short plan section here; balance re-run |
| R3 | M8f2 commander AI | F1–F4, F6–F8, F10, F12, E7, D10, B34, B37 | COA by utility over templated courses of action; OPFOR plans |
| R4 | M8g2 plans and control | G1–G6, (G7 as a typed order line) | |
| R5 | Art direction and client | J3, J4, N3, N5, style system, PAPER theme | |
| R6 | M8h2 terrain | H1–H6, H11 | real-world import from GeoTIFF DEM + OSM XML without GDAL |
| R7 | Content | I2, I4–I6, I10, Q7, campaign (J2) | |
| R8 | Shell, editors, AAR | J1, J6, J7, J11–J14, C1/C5/C6/C7 editor gaps, D7–D9 | |
| R9 | Fidelity leftovers | B25–B32, D4, N4, N8, N12, N7 | |
| R10 | M9 Tier 3 | T1, T2, T6, T7 | data/era packs, `estimate` + speculative notes |
| R11 | Production pass | performance on old hardware (H6, Z5), crash-free soak runs, guide rebuild | 1.0.0 |

Every block follows the CLAUDE.md rules: data with sources, doctrine citations, golden hash changed only deliberately, balance batch re-run when tuning moves, docs and TODO updated, `just check` green before each commit.

## Closing pass (2026-12-06)

The user asked Claude to take the lead and close every open TODO item except multiplayer (V2). Work runs in waves of parallel branches (one git worktree each, merged into `main` one at a time by the session, golden hash recomputed at each sim merge):

| Wave | Branch | Items |
|---|---|---|
| 1 | `wp/terrain` | H1, H2, H4, H5, H6, H11, D7, D9 (generator: bridge classes by road class) |
| 1 | `wp/client-ui` | E8, E10 (client), J12, J13, J14, J15, I5, C1/C3/C4/C5 editor rows, D8 (editors) |
| 1 | `wp/ai` | F1, F2, F12, F13, E7, D10, B37, I10 |
| 1 | `wp/fidelity` | B25–B32, N8, N12, T8, E9, E10 (sim), C5/C6 (sim), D8/D9 (sim) |
| 2 | later branches | G1–G7; AIR AS1–AS8; N4, D4; content and campaign (I2, I3, I6, Q7, V1, V4, N7) |
| 3 | later branches | J6, J7, J11, N3, N5; docs pass; K5 checklist up to the tag |

Items that only the user can close: QB-H (hand play) and the major release's tag and push (K5 closed: no 0.1.4). An item may also be closed by a recorded decision not to build it (as F6), with the reason in the TODO.
