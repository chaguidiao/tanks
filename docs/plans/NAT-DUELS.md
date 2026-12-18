# National tanks: duel record (TODO NAT7, 2026-12-13)

`tanks-headless duel --shooter <tank> --target <ref> --year <y> --ranges 1000,2000,3000 --trials 100` (frontal aspect, one shooter, the target does not fire back). The year is the later of the shooter's entry and 1987, inside its service dates. The Red reference is the T-72B, or the T-90A from 2004; the Blue one the M1A1, or the M1A2 SEP from 2000. *Pen* is the chance a hit penetrates (1 / 2 / 3 km; `-` = no shot at that range); *kill* is the chance of a kill (any outcome stopping the target) within 120 s at 2 km. Data as of commit af278d8 (before any NAT8 change).

| Shooter | Year | Red ref | Pen 1/2/3 km | Kill 2 km | Blue ref | Pen 1/2/3 km | Kill 2 km |
|---|---|---|---|---|---|---|---|
| AL KHALID | 2001 | T72B | 1.00 / 1.00 / 1.00 | 1.00 | M1A2 SEP | 0.00 / 0.00 / 0.00 | 0.04 |
| ALTAY | 2025 | T90A | 0.19 / 0.18 / 0.14 | 0.92 | M1A2 SEP | 0.91 / 0.72 / 0.00 | 0.63 |
| AMX30B2 | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.10 | M1A1 | 0.00 / 0.00 / 0.00 | 0.03 |
| ARIETE | 1995 | T72B | 0.28 / 0.00 / 0.00 | 0.28 | M1A1 | 0.00 / 0.00 / 0.00 | 0.28 |
| ARJUN | 2004 | T72B | 1.00 / 0.80 / 0.22 | 1.00 | M1A2 SEP | 0.00 / 0.00 / 0.00 | 0.04 |
| CHALLENGER1 | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.27 | M1A1 | 0.00 / 0.00 / 0.00 | 0.29 |
| CHALLENGER2 | 1998 | T72B | 0.00 / 0.00 / 0.00 | 0.25 | M1A1 | 0.00 / 0.00 / 0.00 | 0.03 |
| CHIEFTAIN | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.19 | M1A1 | 0.00 / 0.00 / 0.00 | 0.19 |
| K1A1 | 2001 | T72B | 1.00 / 1.00 / 1.00 | 1.00 | M1A2 SEP | 0.92 / 0.78 / 0.00 | 0.66 |
| K2 | 2014 | T90A | 0.94 / 0.82 / 0.78 | 1.00 | M1A2 SEP | 0.95 / 0.77 / 0.70 | 0.64 |
| LECLERC | 1992 | T72B | 1.00 / 1.00 / 1.00 | 1.00 | M1A1 | 1.00 / 1.00 / 1.00 | 1.00 |
| LEOPARD1A5 | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.25 | M1A1 | 0.00 / 0.00 / 0.00 | 0.26 |
| LEOPARD2A4 | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.26 | M1A1 | 0.00 / 0.00 / 0.00 | 0.26 |
| LEOPARD2A6 | 2001 | T72B | 1.00 / 1.00 / 1.00 | 1.00 | M1A2 SEP | 1.00 / 0.76 / 0.67 | 0.71 |
| LEOPARD2A7 | 2015 | T90A | 1.00 / 0.81 / 0.79 | 1.00 | M1A2 SEP | 1.00 / 0.75 / 0.65 | 0.66 |
| M1A2 SEPV3 | 2020 | T90A | 1.00 / 1.00 / 1.00 | 1.00 | M1A2 SEP | 1.00 / 1.00 / 1.00 | 0.82 |
| M48A5 | 1987 | T72B | 0.78 / 0.00 / - | 0.09 | M1A1 | 0.00 / 0.00 / - | 0.02 |
| M60A1 | 1987 | T72B | 0.67 / 0.00 / 0.00 | 0.08 | M1A1 | 0.00 / 0.00 / 0.00 | 0.02 |
| M60A3 | 1987 | T72B | 0.76 / 0.00 / 0.00 | 0.18 | M1A1 | 0.00 / 0.00 / 0.00 | 0.20 |
| M60T | 2007 | T90A | 0.21 / 0.22 / 0.19 | 0.95 | M1A2 SEP | 0.90 / 0.78 / 0.73 | 0.69 |
| MERKAVA2 | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.11 | M1A1 | 0.00 / 0.00 / 0.00 | 0.04 |
| MERKAVA3 | 1990 | T72B | 0.94 / 0.77 / 0.00 | 1.00 | M1A1 | 0.91 / 0.00 / 0.00 | 0.29 |
| MERKAVA4 | 2004 | T72B | 1.00 / 1.00 / 1.00 | 1.00 | M1A2 SEP | 1.00 / 1.00 / 1.00 | 0.67 |
| PT91 | 1995 | T72B | 0.00 / 0.00 / 0.00 | 0.23 | M1A1 | 0.00 / 0.00 / 0.00 | 0.23 |
| STRV122 | 1997 | T72B | 0.23 / 0.00 / 0.00 | 0.23 | M1A1 | 0.00 / 0.00 / 0.00 | 0.24 |
| T55AM | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.03 | M1A1 | 0.00 / 0.00 / 0.00 | 0.00 |
| T62M | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.06 | M1A1 | 0.00 / 0.00 / 0.00 | 0.02 |
| T72B3 | 2012 | T90A | 0.16 / 0.14 / 0.13 | 0.80 | M1A2 SEP | 0.00 / 0.00 / 0.00 | 0.04 |
| T80BVM | 2017 | T90A | 0.19 / 0.15 / 0.59 | 0.84 | M1A2 SEP | 0.94 / 0.00 / 0.00 | 0.04 |
| T80U | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.15 | M1A1 | 0.00 / 0.00 / 0.00 | 0.05 |
| T80UD | 1987 | T72B | 0.00 / 0.00 / 0.00 | 0.15 | M1A1 | 0.00 / 0.00 / 0.00 | 0.05 |
| T84 OPLOT M | 2009 | T90A | 0.08 / 0.07 / 0.07 | 0.55 | M1A2 SEP | 0.00 / 0.00 / 0.00 | 0.03 |
| T90M | 2019 | T90A | 0.18 / 0.13 / 0.61 | 0.87 | M1A2 SEP | 0.91 / 0.00 / 0.00 | 0.03 |
| TYPE10 | 2012 | T90A | 0.91 / 0.18 / 0.20 | 0.97 | M1A2 SEP | 0.92 / 0.76 / 0.65 | 0.59 |
| TYPE59 | 1987 | T72B | 0.00 / 0.00 / - | 0.00 | M1A1 | 0.00 / 0.00 / - | 0.01 |
| TYPE69 II | 1987 | T72B | 0.00 / 0.00 / - | 0.00 | M1A1 | 0.00 / 0.00 / - | 0.00 |
| TYPE90 | 1990 | T72B | 0.30 / 0.00 / 0.00 | 0.27 | M1A1 | 0.00 / 0.00 / 0.00 | 0.27 |
| TYPE96A | 2006 | T90A | 0.19 / 0.20 / 0.18 | 0.92 | M1A2 SEP | 0.89 / 0.77 / 0.75 | 0.64 |
| TYPE99 | 2001 | T72B | 1.00 / 1.00 / 1.00 | 1.00 | M1A2 SEP | 0.88 / 0.77 / 0.72 | 0.65 |
| TYPE99A | 2011 | T90A | 0.93 / 0.79 / 0.19 | 1.00 | M1A2 SEP | 0.91 / 0.72 / 0.67 | 0.58 |
| ZULFIQAR1 | 1997 | T72B | 0.00 / 0.00 / 0.00 | 0.11 | M1A1 | 0.00 / 0.00 / 0.00 | 0.02 |

## Findings

1. **Penetration order of the modern 125 mm sabots (TODO NAT19).** The Chinese DTW-125 (reference 630 mm at 2 km) penetrates the M1A2 SEP's front 77 % of hits at 2 km from the Type 96A and Type 99, while the Russian 3BM59 (reference 650 mm) penetrates it 0 % from the T-90M, T-80BVM and T-72B3. The penetration model works from the rod (DTW 684 mm at 1,740 m/s; 3BM59 640 mm at 1,650 m/s), so the two rounds come out in the opposite order to their references around the SEP's threshold. Re-fit the rods (or check the references) before tuning anything else.
2. **Leclerc in 1992** penetrates the M1A1's front at 3 km on every hit (OFL 120 F1, 580 mm reference, against a 550 mm turret front): follows the data; check the OFL 120 F1 figure when the books are read (NAT2).
3. **Merkava Mk 3** never fires at 3.6 km or beyond though it detects (found in NAT5); probably its sights' identification range.
4. Cold War 105, 115 and early 120 mm sabots (M60 family, Chieftain, Challenger 1, Leopard 1A5 and 2A4, Strv 122 in 1997, Type 90, Ariete) do not penetrate the T-72B's or M1A1's front at 2 km; their kills come from hits that do not penetrate (sights, gun, tracks). This matches the built-in M1 / T-72 pairings (gunnery tests) and is not changed here.
5. Kills within 120 s against an un-penetrated front (0.2-0.3 at 2 km) come from damage to sights, gun and running gear; a scenario test with return fire is the better balance measure (the balance batch).

## NAT19 re-run (2026-12-13): sabots anchored to their references

Every APFSDS round with a published 2 km penetration now reaches it (DESIGN.md §14 #103). The long-rod model alone had the sourced Russian rods short of their references: 3BM42 472 / 520 mm, 3BM46 540 / 660, 3BM59 598 / 650, 3BM60 569 / 600; the fitted rods (DTW-125 included) were already on theirs. Same command and pairs as above, frozen binary and data snapshot (`out/nat19/`). Rows whose penetration chance moved by any amount or whose kill chance moved by more than 0.08 (the baseline is the table above, with the 3BM42/3BM22 users as re-run for NAT8):

| Shooter | Target | Range | Pen before -> after | Kill 120 s before -> after |
|---|---|---|---|---|
| T-90M (3BM59) | M1A2 SEP | 2 / 3 km | 0.00 -> 0.75 / 0.00 -> 0.65 | 0.03 -> 0.62 / 0.07 -> 0.52 |
| T-80BVM (3BM59) | M1A2 SEP | 2 / 3 km | 0.00 -> 0.79 / 0.00 -> 0.68 | 0.04 -> 0.69 / 0.05 -> 0.45 |
| T-90M, T-80BVM | T-90A | 1 km | 0.18 -> 0.91, 0.19 -> 0.94 | 0.92 -> 1.00, 0.93 -> 1.00 |
| T-80U, T-80UD (3BM42) | M1A1 | 1 / 2 km | 0.00 -> 0.84 / 0.00 -> 0.72 | 0.09 -> 0.70 / 0.05 -> 0.53 |
| T-80U, T-80UD | T-72B | 1 / 2 / 3 km | 0.00 -> 1.00 / 0.68 / 0.64 | 0.18 -> 1.00 / 0.15 -> 0.96 / 0.07 -> 0.86 |
| PT-91 (3BM42 class) | M1A1 | 1 / 2 km | 0.00 -> 0.86 / 0.00 -> 0.73 | 0.22 -> 1.00 / 0.23 -> 1.00 |
| PT-91 | T-72B | 1 / 2 / 3 km | 0.00 -> 1.00 / 0.69 / 0.17 | 0.22 -> 1.00 / 0.23 -> 1.00 / 0.18 -> 0.72 |
| T-84 Oplot-M | T-90A | 1 km | 0.08 -> 0.16 | 0.59 -> 0.87 |
| Altay (MKE, 600 mm) | M1A2 SEP | 2 km | 0.72 -> 0.00 | 0.63 -> 0.03 |
| Altay | T-90A | 2 km | 0.18 -> 0.14 | 0.92 -> 0.84 |
| Arjun | T-72B | 2 km | 0.80 -> 0.73 | 1.00 -> 1.00 |

Findings:
1. The NAT7 order problem is gone: at 2 km against the M1A2 SEP the T-90M and T-80BVM (3BM59, 650 mm) penetrate 75-79 % of hits, the Type 96A and Type 99 (DTW-125, 630 mm) 77 %; both defeat the 600 mm hull front, neither the 760 mm turret front.
2. The 3BM42 now does what NAT8 meant it to: 520 mm at 2 km, more inside it, so the T-72B family and the PT-91 penetrate the M1A1's front at 1-2 km (the A1's turret front still stops it at 2 km in most hits). Three sim tests that used a T-72B as a stand-in opponent for M1A1s (`m7a` smoke drill, `m7d` near-miss suppression, `m8d` breach and bridge fixtures) now use the T-72A so they still test their drills.
3. Balance batch (23 authored scenarios, seeds 1-8, against the NAT8 batch, `out/nat19/batch_all.csv`): 9 of 184 battles differ; Blue wins 144 -> 143, Blue vehicles lost 411 -> 413, Red 1,537 -> 1,536. Largest: `m8d-deliberate-breach` Blue 6/8 -> 5/8. The authored scenarios mostly pit M1/M1A1 against T-72s at ranges and aspects where the change matters little; no retune.
4. The Altay's drop is a knife-edge, not a change of strength: the MKE's 600 mm reference equals the SEP's 600 mm hull front estimate, and penetration needs to exceed the armour; the unanchored model gave 600.2 mm. Both figures are estimates; left as they are.

## NAT12 (2026-12-13): Strv 103B and 103C

Same command, frontal, 100 trials. Pen 1/2/3 km; kill within 120 s at 1 / 2 / 3 km.

| Shooter | Year | Target | Pen 1/2/3 km | Kill 1/2/3 km |
|---|---|---|---|---|
| STRV 103B (L52-class APDS) | 1985 | T-72B | 0.00 / 0.00 / 0.00 | 0.19 / 0.13 / 0.04 |
| STRV 103B | 1985 | M1A1 | 0.00 / 0.00 / 0.00 | 0.06 / 0.02 / 0.00 |
| STRV 103C (M735 stand-in) | 1990 | T-72B | 0.00 / 0.00 / 0.00 | 0.31 / 0.18 / 0.10 |
| STRV 103C | 1990 | M1A1 | 0.00 / 0.00 / 0.00 | 0.01 / 0.04 / 0.01 |

As finding 4: the period's 105 mm rounds do not defeat either front; the kills are sights, gun and running gear. The Swedish sabots of the period have no public figures (stand-ins named in the vehicle files).

## NAT4 (2026-12-18): older fleets

Same command, frontal, 100 trials; T-72B and M1A1 as references, the T-72A and M1 for the two tanks that left service before those entered. Pen 1/2/3 km; kill within 120 s at 1 / 2 / 3 km (`-` = no shot at that range).

| Shooter | Year | Target | Pen 1/2/3 km | Kill 1/2/3 km |
|---|---|---|---|---|
| LEOPARD 1A3 | 1987 | T-72B | 0.00 / 0.00 / 0.00 | 0.15 / 0.13 / 0.03 |
| LEOPARD 1A3 | 1987 | M1A1 | 0.00 / 0.00 / 0.00 | 0.00 / 0.01 / 0.00 |
| LEOPARD 1A2 (IT) | 1987 | T-72B | 0.00 / 0.00 / 0.00 | 0.15 / 0.13 / 0.03 |
| AMX-30B | 1981 | T-72A | 0.00 / 0.00 / 0.00 | 0.10 / 0.09 / 0.01 |
| AMX-30B | 1981 | M1 | 0.00 / 0.00 / 0.00 | 0.01 / 0.00 / 0.00 |
| CHIEFTAIN MK 5 | 1983 | T-72A | 0.00 / 0.00 / 0.00 | 0.17 / 0.16 / 0.01 |
| CHIEFTAIN MK 5 | 1983 | M1 | 0.81 / 0.00 / 0.00 | 0.61 / 0.03 / 0.00 |
| TYPE 74 | 1987 | T-72B | 0.00 / 0.00 / 0.00 | 0.13 / 0.11 / 0.05 |
| K1 | 1987 | T-72B | 0.86 / 0.00 / 0.00 | 1.00 / 0.29 / 0.23 |
| K1 | 1987 | M1A1 | 0.00 / 0.00 / 0.00 | 0.28 / 0.28 / 0.20 |
| TYPE 88B | 1988 | T-72B | 0.00 / 0.00 / - | 0.15 / 0.08 / 0.00 |
| TYPE 85-IIAP | 1992 | T-72B | 0.00 / 0.00 / - | 0.09 / 0.12 / 0.00 |
| MAGACH 6B | 1987 | T-72B | 0.67 / 0.00 / 0.00 | 0.99 / 0.08 / 0.08 |
| MAGACH 6B | 1987 | M1A1 | 0.00 / 0.00 / 0.00 | 0.04 / 0.02 / 0.03 |
| AML-90 | 1987 | T-72B | 0.00 / - / - | 0.09 / 0.00 / 0.00 |

The duel shooter is halted, so the Italian Leopard's missing stabiliser does not show (same results as the 1A3). The Type 88B and Type 85-IIAP keep the Type 69-II's 2.5 km engagement range (estimate), hence no shot at 3 km. As in NAT7, the period 105 mm rounds do not defeat the T-72B or M1A1 fronts; kills come from sights, gun and running gear.
