<div class="part"><div class="pn">PART II</div><div class="pt">Advanced</div>
<p>Routes and checkpoint plans, code words, contingencies, the context menu, artillery, smoke and terrain analysis. Then a look under the bonnet: how detection, gunnery, armour and damage are modelled, and how to use the database, the after-action review and the editors.</p></div>

# Routes, drafts and the Shift key

## One control model

A platoon's orders *are* its plan: a list of checkpoints to pass, with optional instructions at each. There is one way to build that list, and two mouse gestures cover nearly everything:

- **Right click** *replaces* the platoon's orders with "move here".
- **Shift + right click** *appends* a checkpoint to them.

Holding <kbd>Shift</kbd> works like a temporary mode: while it is down, each right click adds a checkpoint to a **draft**, and when you let go the draft is sent as one radio order. <kbd>Shift</kbd>+<kbd>B</kbd> appends a battle position at the end of the route, and <kbd>Shift</kbd>+<kbd>Z</kbd> appends "fire smoke here".

## The draft strip, undo and Esc

Whenever a draft exists, a strip appears above the command card: `DRAFT · n CHANGES`, **SEND**, **REVERT**, **UNDO**, **REDO**.

| Key | Effect |
|---|---|
| <kbd>Enter</kbd> | Send the draft |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo / redo a draft edit. After a right click replaced a plan, <kbd>Ctrl</kbd>+<kbd>Z</kbd> brings the old plan back as a draft |
| <kbd>Esc</kbd> | Step back *one* level: cancel a pending click, then the tool, then the timing, then the selection. **Esc never throws a draft away**; the draft waits until you return to it |
| **REVERT** | Drop the draft. It asks for a second press when the draft holds several edits |

Drafts belong to their platoon. If you select another platoon, the draft is parked and comes back when you reselect the first one.

## How a route is executed

The route crosses the radio once. The platoon then plans each leg separately (so it really visits every checkpoint), keeps its formation through the checkpoints, and after a contact drill resumes with only the checkpoints it hasn't passed yet. A checkpoint counts as reached when a mobile vehicle is within about 60 m of it, allowing for its place in the formation.

# Checkpoint plans

A **checkpoint plan** is a route in which every leg and every checkpoint can carry its own instructions. It turns "move here" into something like *"move in column at top speed to CP 1, then in wedge at 15 km/h to CP 2, occupy a hull-down position there facing north-east and wait for code word HAMMER; on HAMMER pop smoke and advance in line to CP 3; if you meet the enemy within 2 km on the way, fall back to CP 4 instead."*

The whole plan is one radio order. Everything it says to do later happens without further transmissions, which is why plans beat improvised orders in a fight.

## Building a plan

1. Select a platoon and press **PLAN** (<kbd>P</kbd>). A draft starts from the plan last sent, the running plan, or the current route.
2. **LMB** adds checkpoints at the end. Drag a checkpoint to move it, <kbd>Del</kbd> deletes the selected one, <kbd>,</kbd> and <kbd>.</kbd> step through them.
3. **RMB on a checkpoint** opens its menu; **RMB on a leg** inserts a checkpoint or sets the leg.
4. **SEND** (<kbd>Enter</kbd>) issues the plan.

::fig x-plan-new | crop=440,30,1160,650 | pins=1@700,520;2@760,229;3@1000,159;4@1440,195;5@1440,300;6@1450,671 | A new plan with four checkpoints. Each CP shows its ETA <span class="pinref">1</span>–<span class="pinref">3</span>; the panel lists the CPs <span class="pinref">4</span> and the selected CP's settings <span class="pinref">5</span> (all **KEEP** / **NONE** so far); the draft strip <span class="pinref">6</span> counts four changes.

## The checkpoint menu

::fig g-plan-cpmenu-wait | crop=600,30,820,650 | pins=1@744,449;2@744,469;3@744,489;4@744,509;5@744,529 | RMB on CP 2 of the example plan, with the WAIT submenu open.

| | Row | Contents |
|---|---|---|
| <span class="pinref">1</span> | **LEG TO CP** | Settings for the leg *arriving* at this CP: **SPEED**, **FORMATION**, **TECHNIQUE**, **WEAPONS**, **ON CONTACT**, **ON AMBUSH** (rockets or missiles from close range: **REVERSE OUT** by default, **DRIVE THROUGH**, or **HALT AND FIGHT**), **BUILT-UP** (tanks without dismounts **AVOID** villages and towns by default; **ENTER** drives through), **NO EFFECT** (rounds hit without effect: **SHIFT FIRE** to another target by default, or **STAY ON** it), **ON OBSTACLE** (**BYPASS**, **BREACH** or **HALT**, see {{ch:Obstacles and breaching}}). **KEEP** = don't change. The card's **ON CONTACT** list holds ON AMBUSH, BUILT-UP, NO EFFECT and ON OBSTACLE too, for the platoon now. The settings take effect as the lead section passes the previous CP |
| <span class="pinref">2</span> | **AT CP** | Actions, in order, on arrival: **FACE…** (a bearing), **OCCUPY BP** (hull-down or turret-down, facing a direction; the plan holds until the BP is reported set), **SMOKE SCREEN**, **ENGINE SMOKE ON/OFF**, **FIRE SMOKE AT…** (tank smoke rounds), **CALL FOR FIRE AT** (HE or smoke), **REQUEST AIR** (an air asset on a clicked target), **REPORT**; for a platoon of carriers **DISMOUNT** and **MOUNT** (the plan holds until the squads are out or aboard); for a dismount platoon only **OCCUPY BUILDING** (the house at or next to the CP), **OCCUPY BUILDINGS FACING…** (one squad to each house within 200 m that sees the direction you click), **CALL FOR FIRE AT** and **REPORT** |
| <span class="pinref">3</span> | **WAIT** | Hold at the CP until a condition is met (next table). A CP with no actions and no wait is a pass-through: the formation flows through it |
| <span class="pinref">4</span> | **ON RELEASE** | Actions to run when the wait ends, before the next leg: the classic "on HAMMER: smoke, fire, go" |
| <span class="pinref">5</span> | **IF ON LEG** | A **branch**: if a condition happens while on the leg to this CP or while waiting here, continue at another CP instead. A branch is carried out at once, even in the middle of a contact or ambush drill, and the platoon does not halt for contact again for a minute while it leaves (it still returns fire). It waits only for a dismount or mount in progress, so no squad is left behind |

Below these: **MOVE CP…**, **INSERT CP BEFORE**, **CPS ON PHASE LINES** (below), **DELETE CP**, **START HERE** (the plan begins at this CP when sent) and **CLEAR PLAN**. Items ending in "…" take one more map click (a bearing or a target point).

### Wait conditions

| Condition | Released when |
|---|---|
| **CODE WORD** ▸ HAMMER, ANVIL, SWORD … | You send that code word (after the platoon started waiting) |
| **FOR** ▸ 1–15 MIN | That much time has passed since arrival |
| **UNTIL** ▸ clock time | The scenario clock reaches the time |
| **ENEMY CROSSES** ▸ PL … | A fresh contact is reported beyond that phase line |
| **ENEMY IN** ▸ OBJ / BP / TRP | A fresh contact is inside that objective, battle position, or near that target reference point |
| **PLT REACHES** ▸ PLT *n* ▸ CP *m* | Another platoon reaches one of its checkpoints. Use it to sequence platoons ("2nd moves when 1st is at CP 3") |
| **NONE** | No wait |

Once a wait is set, **ADD CONDITION** adds another from the same lists (picking one already in the wait takes it out) and **MATCH** chooses whether **ALL** of them must hold or **ANY ONE** releases: `HAMMER OR 5 MIN` goes on the code word, or after five minutes if it never comes. Branches combine the same way. There is one level only: all of a list, or any of it.

### Branch conditions

**IF CONTACT < 1 / 2 / 3 KM**, **IF UNDER FIRE**, **IF AMBUSHED**, **IF OBSTACLE**, **IF AIR ATTACK**, **IF JAMMED**, **IF STRENGTH <= 3 / 2**, each followed by **GO TO CP n**. On the map a branch is a dotted arrow to the target CP, labelled with its condition.

<div class="warn" markdown="1">
Every condition reads *your* picture: what your crews have reported, never the truth. "Enemy crosses PL RED" fires when a contact is *reported* beyond the line. A well-hidden enemy can cross without triggering anything.
</div>

## Reading a plan on the map

::fig g-plan-draft | crop=560,30,1040,650 | pins=1@890,60;2@750,417;3@708,471;4@818,647;5@790,229;6@860,272 | The example plan (`docs/plans/example-plan.ron`) as a draft.

| | |
|---|---|
| <span class="pinref">1</span> | CP 3 with its badges: ETA `?+1:31`, `BP HD 0800` (hull-down BP facing 0800 mils), `WAIT ANVIL` |
| <span class="pinref">2</span> | CP 2: `WAIT HAMMER`, `THEN SMOKE` (the on-release action) |
| <span class="pinref">3</span> | CP 4, the fall-back position reached only by the branch |
| <span class="pinref">4</span> | CP 1, `ETA 06:00` |
| <span class="pinref">5</span> | A mid-leg label: `25 KM/H · LINE · CONTACT CONTINUE`. Speed is also shown as tick marks across the leg |
| <span class="pinref">6</span> | The branch: `IF CONTACT < 2.0 KM` → CP 4 |

**Drafts** are dashed in the draft colour (amber), a **sent** plan is dashed until acknowledged, and a **running** plan is solid. **ETA** is estimated from the terrain and the leg's speed. After a wait whose end can't be predicted (a code word, an enemy movement), later ETAs read `?+m:ss`: *m:ss after that wait is released*. The ETA uses planning speeds over dry ground; in practice expect platoons to be somewhat slower, especially when forming up or in rain.

## Running plans

::fig g-plan-waiting | crop=0,30,1600,850 | pins=1@125,142;2@1440,240;3@545,812;4@1550,750 | The example plan at 06:04. 1st Platoon reached CP 2 and is occupying its battle position. The code-word strip <span class="pinref">1</span> shows HAMMER: `1 MOVING` (not set yet); the step list <span class="pinref">2</span> highlights CP 2; the radio <span class="pinref">3</span> reports `CP 2. WAITING HAMMER.`; the PLAN button <span class="pinref">4</span> shows progress (`CP 2/4`).

- **Editing a running plan:** press **PLAN** again. The draft starts from the running plan; when you send it, it keeps its progress (it starts at the current checkpoint).
- **Posture orders while a plan runs** (formation, speed, weapons, technique, on contact) change the leg in progress up to the next stop, so the next pass-through checkpoint doesn't undo them. Later legs keep their planned settings.
- **HALT** pauses the plan; **RESUME** continues the same step.
- **A new move, battle position or break-contact order replaces the plan.** The ghost line warns you (`REPLACES PLAN`), and <kbd>Ctrl</kbd>+<kbd>Z</kbd> brings the old plan back as a draft.

## The playbook and the execution matrix

**SAVE AS PLAY** (<kbd>S</kbd> in the checkpoint menu) keeps the draft in your **playbook**, in the platoon's own frame: positions relative to the platoon, turned so that "forward" is toward the last checkpoint. **PLAYBOOK** (<kbd>K</kbd> in the map menu, a platoon selected) lays a play down for that platoon as a draft, forward toward the point you right-clicked: a drill learnt once ("bound to the crest, occupy a BP, wait for HAMMER, smoke and go") is reused anywhere without redrawing it. Positions, bearings, leg settings, actions, code words, times and conditions about the platoon itself come along; conditions that name a phase line, an objective, another platoon or a clock time do not (add them again). Plays are files in `plays/` next to the options file (`play-1.ron`, …); rename them to name them.

**MATRIX** (top bar, <kbd>Ctrl</kbd>+<kbd>M</kbd>) shows the **execution matrix**: a row per platoon and a column per phase, H-HOUR and then each code word in the order the plans wait for it. Each checkpoint sits in the phase of the last code word its platoon waited for, with its actions, waits and branches, so you can check at a glance who does what on HAMMER (FM 6-0). Drafts are included and marked `(DRAFT)`; a platoon without a plan shows its task.

<div class="doctrine" markdown="1">
<span class="label">Realism note</span>
Real orders are mostly intent plus a few control measures, and subordinates use their initiative. A short plan with one or two contingencies is more realistic, and usually works better, than a long rigid script. The defaults leave the platoon AI free to react (contact drill on).
</div>

# Code words and synchronised action

A **code word** is a short signal agreed in advance. One transmission reaches every platoon at once and releases everything waiting on it. Code words let several platoons act at the same moment ("on HAMMER, everyone fires smoke and moves"), which is very hard to do with separate orders and their separate radio delays.

The doctrine pack provides the words: HAMMER, ANVIL, SWORD, SHIELD, FALCON, RAVEN, COBRA, TIGER, EAGLE.

## The code-word strip

As soon as a sent plan or contingency waits on a code word, the word appears in the **CODE WORDS** box under the order of battle, with each waiting platoon's state taken from its own reports:

| State | Meaning |
|---|---|
| `1 SET` | Platoon 1 is holding at the checkpoint that waits on the word (and its BP, if any, is set) |
| `1 MOVING` | On its way there, or still settling into its BP |
| `1 LATER` | Its wait on this word is at a later checkpoint |
| `ALL SET` | Everyone waiting is ready. With **PAUSE WHEN SET** on, the clock stops here so you can choose the moment |
| `1 CONTINGENCY` | A contingency order ({{ch:Control measures and contingencies}}) waits on it |
| `ACK 3` | Three platoons acknowledged the word on the net (`1: HAMMER, WILCO.`), a few seconds after it was sent |
| `NO ACK 2 4` | Platoons 2 and 4 had not acknowledged 14 seconds after the transmission. Without jamming this does not happen; under jamming they did not hear it. **Send the word again** from the same button: it reaches those that missed it, and platoons that already acted on it are not affected |

**Click a word** or press <kbd>Ctrl</kbd>+<kbd>1</kbd>–<kbd>9</kbd> (its place in the list: HAMMER = 1) to send it. The radio says `ALL STATIONS, CODE WORD HAMMER.` and `HAMMER: ALL SET.` when everyone is ready.

::fig g-plan-hammer | crop=0,30,1600,850 | pins=1@125,142;2@560,750 | 40 seconds after HAMMER. The platoon finished setting into its BP, fired its smoke salvo (radio <span class="pinref">2</span>: `SMOKE LAUNCHED` ×4) and is advancing in line to CP 3. Only ANVIL is left in the strip <span class="pinref">1</span>.

<div class="note" markdown="1">
A code word counts only if it is sent *after* the platoon started waiting. Sending HAMMER early does nothing for a platoon that is still on its way. A code word always arrives unless an enemy jammer is working on the platoon's net ({{ch:Electronic warfare}}): then the platoon misses it and does not acknowledge.
</div>

# Electronic warfare

Some scenarios give the enemy a ground **jammer** (AN/TLQ-17A, R-330B, Borisoglebsk-2 by date). A platoon inside its radius and line of sight (terrain masks jamming as it masks sight) loses some of its transmissions: reports and orders are repeated after a short wait (`SAY AGAIN`), a code word may be missed. Frequency-hopping radios (SINCGARS from 1988, R-168 from 2006) resist a barrage jammer better.

| Sign | Meaning |
|---|---|
| `JAMMED` before the task on the roster | The platoon's net is being jammed (it reported `JAMMING, DIRECTION …` with a rough bearing to the jammer) |
| `NO ACK` on the code-word strip | The platoon missed the word: send it again |
| **JAMMED** wait and branch condition | A plan can switch to a fallback leg when the net is jammed ({{ch:Checkpoint plans}}) |

**Direction finding.** A scenario can also give a side direction-finding stations (AN/TRQ-32 TEAMMATE from 1988, a Soviet mobile VHF direction finder from 1970). When two of them hear a transmission (a platoon's report, a jammer on the air) their bearings cross into a fix, a contact a few hundred metres from where the emitter really is, drawn as a small red diamond with a cross inside a ring for the error and labelled `DF FIX RADIO` or `DF FIX JAMMER` with its age (nothing has been seen there); the enemy does the same to your platoons, so a talkative platoon gives away its headquarters. A jammer located this way can be silenced with a fire mission on the fix: it is a truck, and once knocked out it stays off the air.

Plans already sent need no transmission, so a plan that holds its own checkpoints keeps working under jamming. The DATABASE (COMBAT MODELS: **RADIOS**, **JAMMERS**) lists radios and jammers with their sources. The scenario editor places jammers (<kbd>J</kbd>) and direction-finding stations (<kbd>F</kbd>) on the COMMS page.

# Realism options

Two options change every engagement, so they are off unless the scenario or you turn them on. **FRATRICIDE**: crews can mistake your vehicles for enemies, so friends are engaged unless identified or seen where your picture puts your own units. **POSITION LAG**: your own units show where they last reported, by the era's position reporting, instead of exactly. Authored scenarios carry their own setting (scenario editor, COMMS page); quick battles set them in the setup; OPTIONS can force either on or off. Your thermal sights identify your own vehicles faster from 2003 with combat identification panels and from 2011 with the full set of panels and infrared beacons (Blue only). Own artillery bursts that hurt your own units count as fratricide too. In the after-action review a fratricide hit is drawn as a dashed amber line from the shooter to the victim with the words `FRIENDLY FIRE`, an `FF` tick on the timeline and a count in the side's statistics.

# Control measures and contingencies

## Graphics: phase lines, objectives and TRPs

**GRAPHICS** (<kbd>G</kbd>) opens a list: **PHASE LINE**, **OBJECTIVE**, **TRP**. Graphics are shared with all your platoons at once and need no radio time.

| Graphic | How to draw | What it is for |
|---|---|---|
| **Phase line** (PL RED, PL BLUE …) | LMB for each point, <kbd>Enter</kbd> or RMB to finish, <kbd>Backspace</kbd> removes the last point | A named line to report against (`300 M BEYOND PL RED`) and to trigger on (enemy crosses) |
| **Objective** (OBJ A, OBJ B …) | LMB the centre, LMB again for the radius | An area to attack or watch; plan waits can trigger on "enemy in OBJ A" |
| **TRP** (TRP 1, 2 …) | LMB once | A *target reference point*: a recognisable spot used to describe targets and to trigger on |

::fig x-pl-tool | crop=380,30,890,340 | w=80 | Drawing a phase line: three points placed, the fourth follows the mouse.

RMB on a graphic opens its menu: **MOVE TO** (orders the selection there), **CALL FOR FIRE ON**, **LOS FROM HERE**, **MOVE GRAPHIC** (the next left click puts it down there), **RADIUS +100 M** / **RADIUS -100 M** (objectives and battle positions), **TURN 45°** (battle positions), **DELETE**. A changed graphic keeps its name, and contingencies and plan waits that use it follow it.

## Contingency orders (TIMING)

**TIMING** (<kbd>K</kbd>) changes when the *next* order is carried out. It cycles:

| Value | The next order executes |
|---|---|
| **NOW** | Immediately (normal) |
| **ON CROSSING** | When an enemy is reported crossing the phase line drawn most recently |
| **+5 MIN** | Five minutes from now |

The setting applies to one order and then returns to NOW. The radio confirms `CONTINGENCY SET: ON ENEMY CROSSING PL RED.` and later `CONTINGENCY 1: EXECUTE …` when it fires. Because a contingency is sent before the event, it executes with no radio delay at the critical moment.

**Example:** a platoon in a forward battle position should fall back when Red reaches PL RED. Select it, press <kbd>K</kbd> until **ON CROSSING** shows, then right-click the fall-back position.

Contingencies that have not fired are listed at the bottom of the selection panel (`CONT 1: ENEMY X PL RED -> MOVE`). Click one to change it: **5 MIN LATER** / **5 MIN EARLIER** for a timed one, **PHASE LINE** ▸ another line for a crossing one, or **CANCEL**.

::fig g-cont-menu | crop=1270,30,330,260 | w=50 | A contingency's menu, opened from its row in the selection panel.

# The context menu

Right-click with a short press moves the selection. **Hold** the right button for a quarter of a second (a ring fills around the cursor), or right-click an *object*, and a menu opens instead. Its items do the same as the command card buttons, at the point you clicked.

::fig h-ctx-ground-orders | crop=880,240,720,450 | w=75 | The ground menu, with the ORDERS submenu open.

| Clicked on | Menu items |
|---|---|
| Ground | **MOVE HERE** (with the current speed), **MOVE HERE AT** ▸ speed, **ADD CP**, **BATTLE POSITION HERE**, **SMOKE ROUNDS HERE**, **CALL FOR FIRE** ▸ HE / smoke, **REQUEST AIR** ▸ asset, **DRAW** ▸ phase line / objective / TRP, **LOS FROM HERE**, **VIEWSHED HERE**, **NEXT ORDER** ▸ timing, **ORDERS** ▸ halt, posture lists, smoke, reverse, ammunition, break contact |
| Own vehicle | **SELECT PLATOON**, **SELECT VEHICLE**, **DATA SHEET**, **EDIT PLAN**, **CLEAR PLAN**, **ORDERS** ▸ |
| Contact | **ENGAGE**, **CALL FOR FIRE ON**, **REQUEST AIR ON**, **SMOKE ROUNDS ON**, **LOS TO** |
| Graphic | **MOVE TO**, **CALL FOR FIRE ON**, **LOS FROM HERE**, **MOVE GRAPHIC**, **RADIUS** ±100 M, **TURN 45°**, **DELETE** |
| Plan checkpoint / leg | The checkpoint menu ({{ch:Checkpoint plans}}) / **INSERT CP HERE** and the leg settings |

::fig h-ctx-unit | crop=600,540,400,160 | w=55 | The menu on an own vehicle.

Keyboard: <kbd>↑</kbd>/<kbd>↓</kbd> move, <kbd>Enter</kbd> or <kbd>→</kbd> open, <kbd>←</kbd> or <kbd>Esc</kbd> back, and the bracketed letters jump to an item. Greyed items say why they are unavailable (`NO BATTERY`, `NO SMOKE ROUNDS`, `NO PLATOON SELECTED`). With **PAUSE ON MENU** on, the clock stops while a menu is open: you get as much time as you need to decide.

# Commanding several platoons

Select several platoons with <kbd>Shift</kbd>+click or a box ({{ch:Selecting units}}). Moves, battle positions, posture changes, halt/resume, smoke, ammunition and break contact then go to each of them as separate radio orders. Destinations keep each platoon's offset from the first one selected, so a two-platoon move keeps its frontage.

::fig h-multi | crop=0,30,1600,850 | w=90 | Two platoons selected. The card title reads `PLATOON 1 + 2`.

Store a selection with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd>–<kbd>9</kbd> and recall it with <kbd>Shift</kbd>+<kbd>1</kbd>–<kbd>9</kbd>. Engage orders are per platoon or vehicle.

**One plan for several platoons.** With several platoons selected, **PLAN** drafts a plan for the first one; **SEND** gives every selected platoon the same plan, each checkpoint shifted by the platoon's offset from the first one. Conditions about the platoon itself (under fire, strength, contact) apply to each platoon's own state. Fire missions and air requests in the plan are sent by the first platoon only, so a target is engaged once.

**Phase lines.** **CPS ON PHASE LINES** (<kbd>H</kbd> in the checkpoint or leg menu) puts a checkpoint with **REPORT** wherever the route crosses a phase line you have drawn. With several platoons selected, each of those checkpoints also waits until every platoon of the group is on the line (`PLT 2 ON PL RED`), so the group crosses each line together, as an advance controlled by phase lines does (ADP 3-90). Every platoon's copy sits on the line itself, not merely shifted. A platoon that has been destroyed is not waited for. Add a code word to the wait (**ADD CONDITION**) to hold the group on a line until you release it.

# Infantry

Infantry is in the game to support and threaten tanks, not as a war of its own. A dismounted **squad** is one element on the map with a strength in men, a posture and its weapons. Squads riding in their carriers are simply part of the carrier: they are not seen, do not see, and share its fate (a penetration costs about a third of the men, a catastrophic kill all of them; survivors bail out).

## Squads and their carriers

IFVs (M2 BRADLEY, BMP-2) carry squads; the roster lists the men aboard. The squads of a carrier platoon form a **dismount platoon** with the callsign `<platoon>-D` (for example `2-D`), which you select and order like any platoon.

- **DISMOUNT** (<kbd>U</kbd>, on the carrier platoon or its dismount platoon): the carriers halt for the ramp drill, and the squads get out and take security behind them. Order it short of the danger, not in it: the drill is counted only while the carriers stand still.
- **MOUNT** (<kbd>U</kbd> again): the squads walk back and board.
- A move or plan given to the dismount platoon while its squads still ride starts once they are out.

::fig i-dismount | crop=560,420,480,170 | w=60 | Platoon 1 has dismounted: each squad (1-1A, 1-2A, 1-3A, with its strength in men) has taken up security behind its carrier.

::fig i-dismount | crop=1272,36,322,180 | w=40 | The card of the dismount platoon 1-D: men, effective squads, how many still ride, and one row per squad.

Squads move on foot: slowly, through woods and over ground no vehicle can cross, and into buildings only through their doors. A dismount platoon moves on line.

## Buildings

Select squads and press **OCCUPY BLDG** (<kbd>B</kbd>), then click a house, or simply right-click a house. The squads go in by its doors, as many as its floor area holds, at most four. Inside, they are seen and engaged only through the wall facing the enemy, from the upper floor, and they are protected by the building's class: a timber house stops little, a masonry house stops machine-gun fire and needs HE to clear. The plan action **OCCUPY BUILDINGS FACING...** lets the squads pick the houses that cover a direction themselves: masonry, upper floors and the forward houses first, one squad per house.

HE wears buildings down. Each artillery burst or main-gun HE round on a house adds to its damage, and once a timber house, then a masonry one, has taken enough it **collapses**: the squads inside take losses and are out in the open, and the footprint is drawn hatched and labelled **RUBBLE**. Rubble is lower than the house was, so it no longer hides what stands behind it, and no squad can occupy it. Heavy tanks (30 t and more) can also **push through** a wooden house or shed at a crawl, bringing it down as they enter, at some risk of throwing a track; masonry houses stop every vehicle.

## Postures and fire

A squad is **moving**, **halted** or **dug in** (after a few minutes in place, or at once in a building). Each posture is smaller and harder to find than the last; tall crops in summer hide a halted squad too. Under fire a squad runs the **react to contact** drill: it stops, takes cover and continues once it is quiet.

Small arms rarely kill, but they **suppress**: a pinned squad stops moving and fires slower and worse. Your tanks use the coaxial machine gun on squads in the open and HE on squads behind walls. The squad card shows strength, posture, suppression and weapons.

## Anti-tank teams and ambushes

Enemy squads carry rocket launchers (RPG class), and missile teams carry guided missiles. A set-up squad waits until a vehicle comes inside its trigger range and prefers a flank shot. A **launch gives the shooter away**: a launch cloud shows for 3 s, and your crews treat a squad seen launching as their first target. A guided missile misses if its gunner is pinned during the flight, so firing back at once saves tanks.

A rocket or missile from a squad within 400 m is an **ambush**. The platoon's **ON AMBUSH** setting decides the drill (card under ON CONTACT, or per leg in a plan): **REVERSE OUT** (the default: smoke, reverse 150 m, then fight), **DRIVE THROUGH** (smoke and full speed out of the kill zone) or **HALT**. The plan condition **AMBUSHED** branches a plan when it happens.

## Built-up ground

Tank platoons on their own route round villages and towns, as doctrine says they should: the streets are where infantry kills tanks. A leg set to **BUILT-UP ENTER**, a carrier platoon in the group or friendly squads on the ground within 300 m lift the rule. To take a village, dismount the infantry short of it, let the squads clear the houses, and bring the tanks in behind them as a fire base.

# Fire support

Some scenarios give you an artillery battery, shown in the **FIRE SUPPORT** box (for example `ARTY 1 155 MM SP BATTERY · HE 72 SMK 16 READY`). The guns are kilometres away and not on the map; you call for fire over the radio like a real company commander.

## Calling for fire

1. Press **CALL FIRE** (<kbd>Y</kbd>). Press <kbd>Y</kbd> again to step through **HE** (high explosive), **SMOKE** and, when a battery has them, **MINES** (scatterable anti-tank mines).
2. LMB the target point (or use the context menu: **CALL FOR FIRE** ▸ …).

The mission then runs like a real one:

| Radio | What is happening |
|---|---|
| `TO ARTY 1: FIRE MISSION, GRID 051 047, HE, FIRE FOR EFFECT, OVER.` | Your call (with the usual radio delay) |
| `ARTY 1: FIRE MISSION, GRID 051 047. SHOT IN 95 SECONDS, OVER.` | Accepted. The fire direction centre (FDC) computes the firing data: about 75 s for a Western battery, 90 s for Red |
| `ARTY 1: SHOT, OVER.` | The guns have fired; the shells are in the air (8 s plus about 3.6 s per km of range) |
| `ARTY 1: SPLASH, OVER.` | Five seconds before each volley lands |
| `ARTY 1: ROUNDS COMPLETE, END OF MISSION.` | Done. An HE mission is three volleys from four guns, 15 s apart; a smoke mission is one volley |

A **MINES** mission (155 mm RAAMS rounds, Western batteries from 1980; the FIRE SUPPORT box shows `MINE` and the rounds left) lays a minefield about 400 m wide and 200 m deep across the line of fire at the aim point. Use it to close a gap in front of an attack or behind an obstacle the enemy has breached. The mines are your own obstacle: your platoons plan round them too.

A mission can be refused: `UNABLE. OUT OF RANGE` / `BELOW MINIMUM RANGE` (155 mm: 2–22 km) / `NO AMMUNITION` / `MISSION IN PROGRESS` / `DISPLACING` / `OUT OF ACTION` (every gun lost).

::fig x-fire-impact | crop=700,240,500,200 | w=70 | The mission marker (`ARTY 1 HE`) with the first burst rings next to it, 1.2 km from your tanks.

## Accuracy and adjusting

Artillery is not precise. Every round scatters (the four guns' rounds also spread about 25 m apart), and an unadjusted battery has a **systematic error** too: its rounds fall consistently off target, by about half a per cent of the range plus 1.5–2 mils sideways. A mission at 4 km typically lands 15–20 m off, one at 15 km about 60 m off.

To correct it, watch where the bursts land, then press **ADJUST** (<kbd>J</kbd>) and click where they *should* have landed. The battery shifts its aim by the difference and fires two more volleys after only about 20 s.

<div class="warn" markdown="1">
**You only see bursts near your own troops.** Impacts appear on your map only within 1.5 km of one of your vehicles. ADJUST stays greyed until a burst has been observed, so a mission fired far beyond your front can't be adjusted.
</div>

## Ammunition and moves

A battery's rounds run out. When its HE drops below a quarter of what it started with, its ammunition vehicles drive back to the trains (`ARTY 1: AMMUNITION LOW. RESUPPLY IN 25 MINUTES.`) and return with a full load (`RESUPPLIED. 54 HE, 4 SMOKE.`); the guns keep firing what is left meanwhile. The trains hold two loads, then that is it. The FIRE SUPPORT box shows `RESUPPLY IN … MIN, … LEFT` while they are away.

After three missions from one position (the 152 mm battery: four) a battery moves to avoid counter-battery fire: `DISPLACING. READY IN 5 MINUTES.` It refuses calls until `IN POSITION, READY TO FIRE.` Plan your fires around it: spend missions on what matters, and don't call the third one just before the attack.

**Counter-battery.** A side may have a weapon-locating radar (AN/TPQ-36 and AN/TPQ-37 from the early 1980s, the Soviet ARK-1 from 1977 and Zoopark-1 from 1989). It watches a sector of about 60–90 degrees and locates a battery that fires inside it and inside its range (the AN/TPQ-36 about 14 km, the ARK-1 about 9 km): `RADAR: HOSTILE BATTERY LOCATED, GRID 312 455.` Call a mission on that grid. HE landing in a battery position destroys guns (`UNDER COUNTER-BATTERY FIRE. ONE GUN LOST, 3 IN ACTION.`), and a battery with none left is `OUT OF ACTION`. The commander AI fires on a located battery itself unless an enemy is close to its own forces. A battery's survivability move takes it several hundred metres from where it fired, so a location older than a few minutes is likely empty. On the map a located battery is a dashed red artillery diamond with a ring for the location error and its age (`BTRY (RADAR) 45S`); after five minutes it fades. Repeated locations of one battery show as one marker with the latest age. The scenario editor places radars on the COMMS page, quick battles offer them under **COUNTER-BATTERY RADARS**, and the DATABASE (COMBAT MODELS, **RADARS**) lists each type with its range, sector and in-service years.

## What artillery does

HE wrecks light vehicles (infantry fighting vehicles, reconnaissance vehicles) and damages tanks only with direct or very close hits, but it **suppresses** everyone nearby. A suppressed crew searches worse (up to 50 % fewer detections) and aims and reloads more slowly (up to 80 % slower). Suppression fades in about half a minute once the fire stops. A platoon under artillery fire runs the **react to indirect fire** drill: if moving, it speeds up to clear the area; if stationary, it buttons up and holds.

Artillery **smoke** lays a large white-phosphorus screen (about 45 m across per round, lasting about 100 s) that blocks visible light.

The enemy's commander uses artillery the same way. Expect fire on positions it has reported.

# Air support and air defence

Some scenarios, and quick battles with **AIR SUPPORT** set, give a side attack aircraft or attack helicopters on call. They are crewed aircraft only: a pair of close air support jets (A-10A or A-10C; Su-25 for Red) or a team of two attack helicopters (AH-1F, AH-64A or AH-64D; Mi-24V, Ka-50 or Ka-52 for Red), by date. They are not platoons: you ask for them over the radio, and their crews fly and find the target themselves.

## The AIR SUPPORT box

Under the FIRE SUPPORT box each asset has two lines and three buttons, for example `HOG  2 × A-10A` and `ON CALL · 2 SORTIES · ANTI-ARMOUR`:

| State | Meaning |
|---|---|
| `ON CALL` | Can be tasked; the response time starts with your request |
| `EN ROUTE, ON STATION IN 3 MIN` | Tasked and on its way |
| `ON STATION, 18 MIN PLAYTIME` | Over the battle; jets fly passes, helicopters hold their battle position |
| `RETURNING` / `REARMING, 20 MIN` | Sortie over; it is on call again after the turnaround if sorties are left |
| `NO SORTIES LEFT` / `LOST` | Done for this battle |

**REQUEST** (<kbd>Shift</kbd>+<kbd>Y</kbd>), **ABORT** (<kbd>Shift</kbd>+<kbd>X</kbd>) and **RTB** (<kbd>Shift</kbd>+<kbd>R</kbd>, return to base) act on that asset. The context menu has **REQUEST AIR** on the ground and **REQUEST AIR ON** on a contact, one line per asset. A checkpoint plan can request air on arrival: **AT CP** ▸ **REQUEST AIR** ▸ asset, then click the target.

## Close air support (jets)

1. **REQUEST** (or <kbd>Shift</kbd>+<kbd>Y</kbd>; <kbd>Tab</kbd> steps to the next asset).
2. Set the **MARK** with <kbd>[</kbd>: **NONE** (the crew is talked onto the target), **SMOKE** (your battery fires one white-phosphorus marking round just before each pass, if it has smoke rounds and is free) or **LASER** (a ground laser designator spots the target, from 1982; only then does an A-10C drop laser-guided bombs).
3. **DANGER CLOSE** with <kbd>]</kbd>: the request is refused if any of your units is inside the weapons' risk-estimate distance from the target (425 m for 500 lb bombs) unless you accept it.
4. LMB the target.

`TO HOG: IMMEDIATE CAS, GRID 044 014, MARK SMOKE, OVER.` → `HOG: COPY. ON STATION IN 4 MINUTES.` The flight runs in low from the initial point, parallel to your front where it can and away from known air defence: `HOG1: IN, HEADING 2800.` Each aircraft pops up, searches round the briefed point and releases only on a target it sees within about 400 m of it: `HOG1: TALLY.` If it sees nothing it makes a dry pass (`NO TALLY, RE-ATTACKING.`), and if one of your units is inside the risk distance at release it holds (`ABORTING, FRIENDLIES.`). After each pass `HOG1: OFF, 3 PASSES REMAINING.`; the flight re-attacks a few minutes later from another direction, and goes home when its stores, passes or playtime are used up (`WINCHESTER`, `BINGO`).

The crew picks the store by target: the gun or Maverick against armour, bombs and rockets against infantry and soft targets. Bombs burst like heavy artillery and hurt friend and foe alike.

**Check fire.** While a pass is on, an amber corridor (`ACA HOG CHECK FIRE`) runs from the initial point through the target to the egress. Your battery holds any mission whose line of fire crosses it (`CHECK FIRE, AIRCRAFT ON THE GUN-TARGET LINE. HOLDING.`) and fires it after the aircraft are out.

**ABORT** before the release point means no release on that pass; the flight stays on station for your next request.

## Attack helicopters

1. **REQUEST** the team, LMB the **engagement area** (EA, a 500 m circle where you want the enemy killed).
2. LMB a **battle position**, or press <kbd>Enter</kbd> and the team picks its own: firing positions masked from the EA at a low hover, from which a short climb gives a view of it, a few hundred metres apart and clear of power lines.

`SABRE: ON STATION, IN POSITION.` The map shows `EA SABRE`, the battle position `BP SABRE` and each firing position (`FP`). Each helicopter hides at a masked hover, rises to see over the crest, fires a missile or two (guiding it to impact if it is wire- or radio-guided), drops back down and shifts to another firing position. It is exposed only while it is up. The team goes home when it runs out of missiles or fuel and comes back after rearming if it has sorties left.

## Being attacked from the air, and air defence

A helicopter that shows itself is a target like any vehicle: tank guns, autocannon and machine guns engage it within range. Jets are left to the air defence: ZSU-23-4 and Tunguska guns, Strela-10 and Tunguska missiles, M163 VADS, and Stinger or Igla teams (Strela-3 before 1983). Their radars or crews pick up aircraft over their minimum height; their fire damages an aircraft (it breaks off and goes home) or shoots it down: `HOG: HOG2 SHOT DOWN.` Flares spoil some infrared missiles. Hostile aircraft appear with an air frame (an arch for your own, a pointed arch for the enemy) and a jet or rotor (bow tie) icon with an **A** for attack.

A platoon attacked from the air reports it (`AIR ATTACK, …`) and runs the **react to air attack** drill: by default it **DISPERSES** off the line of the attack, opens its intervals and returns fire, then goes on. Set **ON CONTACT** ▸ **ON AIR ATTACK** to **CONTINUE** to keep going instead, per leg in a plan as well; **AIR ATTACK** is also a plan branch condition.

The commander AI asks for its aircraft too: CAS on fresh contacts on the objective it attacks (marked with smoke if its battery has any), attack helicopters on the enemy closing on the position it defends. It never accepts danger close.

## Power lines

Some maps (the generated *river valley*) have overhead power lines: a thin line with pylon dots, and close in `WIRES 20M`. They do not stop sight or movement on the ground. Helicopters climb over the wires to cross a line, which exposes them for a moment, and never hover next to one.

# Smoke

Smoke blocks sight, and sight decides everything. The game models four sources:

| Source | Order | Size and duration | Blocks |
|---|---|---|---|
| Smoke grenades | **SMOKE** (<kbd>Z</kbd>); crews also fire them automatically within 2 s of coming under fire, at most every 20 s | A wall about 12–14 m deep in front of the vehicle, about a minute | Visible light and near-infrared. **Multispectral** grenades (from 1998) also block thermal sights |
| Engine smoke | **ENG SMOKE** (<kbd>E</kbd>), Red vehicles mostly | A thin trail, 30 s | Visible light |
| Tank smoke rounds | **SMOKE RND** (<kbd>N</kbd>) then LMB, or **SMOKE ROUNDS HERE** | A white-phosphorus shell, 20 m, 70 s; 1–2 rounds per tank across the line of fire | Visible light |
| Artillery smoke | **CALL FIRE** ▸ SMOKE | 45 m per round, 100 s | Visible light |

Smoke drifts with the scenario wind and thins out. On the map it appears as grey discs.

**Using smoke well:**

- Blind the enemy, not yourself. Put smoke rounds *on or just in front of* the enemy position, so they can't see you cross open ground.
- Thermal sights see through most smoke. Against a modern enemy with thermals, ordinary smoke hides you only from the enemy's eyes and day optics.
- Smoke draws attention and artillery. Move as soon as it builds up.
- **BREAK CONTACT** automatically fires smoke before withdrawing.

# Logistics

Tanks carry about forty main-gun rounds and fuel for a day; in a long fight both run out. The status card of a vehicle shows what is left (`MAIN GUN 12/40 RDS`), and an empty tank still fights with what else it has, or not at all.

## Supply points

Some scenarios give a side **supply points** (the `SP` pin on the map, with a dashed circle for the serving area when zoomed in). Select a platoon and press **RESUPPLY** (<kbd>R</kbd>): it drives to the nearest point, waits nearby, and its vehicles are served two at a time. Main-gun rounds go in at about three a minute and fuel at 200 litres a minute, so a platoon is out of the fight for a good quarter of an hour. The platoon card shows the progress (`RESUPPLY AT SP 1: 1 SERVED, 2 QUEUED, 1 DONE`), and the platoon reports `RESUPPLY COMPLETE.` and holds, or `RESUPPLY PARTIAL. SUPPLY POINT SHORT.` if the stock ran out. A new order interrupts it; what was already loaded stays loaded.

Resupply one platoon at a time, behind cover, while the others hold.

::fig l-rear | crop=500,200,700,420 | w=60 | The rear area of LONG DEFENCE: the supply platoon SUP (cargo and fuel truck, supply symbol), the recovery vehicle R-1 (maintenance symbol) and the supply point SP 1 with its serving area.

## Supply trucks

Some scenarios give a side a **supply platoon** (`SUP`): a cargo truck with ammunition and a fuel truck, shown with the supply symbol (a frame with a bar across its lower part). With trucks, resupply can come to the platoon instead (the **tailgate** method): select the platoon and press **RESUPPLY** (<kbd>R</kbd>); when there is more than one source, a short list asks which (**AT SP 1 (SERVICE STATION)** or **BY SUP (TAILGATE)**).

::fig l-sources | crop=1340,615,260,260 | w=35 | RESUPPLY (R) with a supply point and a supply platoon: the source list opens above the card cell.

The platoon holds where it is. The trucks drive to a point about 300 m behind it, then go from vehicle to vehicle, park close behind each one and hand over rounds and fuel at the same rates as a supply point. The platoon card shows `RESUPPLY BY SUP: 1 SERVED, 2 WAITING, 1 DONE`. A tank does not fire its main gun while its rounds are being loaded, but the rest of the platoon fights on. When they are done the trucks report what they have left and drive back: `SUP: RESUPPLY DONE, RETURNING. 120 RDS, 8300 L LEFT.`

Trucks are not armoured. If they come under fire (a shell close by, a shot at them, a truck hit), they stop and withdraw to the point behind the platoon: `SUP: UNDER FIRE, WITHDRAWING.` The resupply is then partial. Enemy gunners take trucks last, after anything that can shoot back, but they do take them, and a truck that burns takes its cargo with it. Bring the trucks forward when the platoon is in cover, not in the middle of a fight.

Emptied trucks go back to reload: select the supply platoon and press **RESUPPLY** (<kbd>R</kbd>), which lists only supply points for trucks (**AT SP 1 (RELOAD)**). They drive there, refuel, take on a full load as far as the point holds it, and report `RESUPPLY COMPLETE.` (about half an hour from empty).

Trucks do not count for victory: they cannot hold an objective, and losing them does not count as losing fighting strength.

## Recovery

A tank with a **mobility kill** (tracks or running gear knocked out) can still shoot, but it cannot move. Some scenarios give a side a **recovery platoon** (`R`): an armoured recovery vehicle such as the M88A1 or the BREM-1, shown with the maintenance symbol (a bar with a jaw at each end, like a spanner) and waiting in the trains.

Select the platoon with the immobilised vehicle and press **RECOVER** (<kbd>O</kbd>, also in the right-click **ORDERS** menu); with more than one recovery platoon a short list asks which. The platoon card lists its immobilised vehicles and where each one is (`M-KILL 1-2 AWAITING RECOVERY · 1-4 UNDER TOW`). The recovery vehicle drives up behind the first one (`R: MOVING TO 1-2.`), takes about five minutes to rig the tow bar, and tows it back to the collection point (`R: 1-2 HOOKED UP, TOWING TO UMCP.`): the `UMCP` pin on the map where the scenario has one, else the place where the recovery platoon waited when you gave the order. It tows at about 16 km/h, slower with a vehicle heavier than it is rated for. Then it goes for the next one, and reports `R: RECOVERY COMPLETE, 2 AT UMCP.` when none is left.

At the collection point the vehicle is repaired, which takes about 40 minutes: `1-2: REPAIRED AT UMCP, OPERATIONAL.` It then moves with its platoon again at the platoon's next order.

A tank whose gun is knocked out (firepower kill) can still drive: drive it back to the recovery vehicle and leave it halted there, and the maintenance team repairs it in about 30 minutes. The computer's commander does this on its own once the enemy is not close, and sends the tank back to its platoon afterwards.

The recovery vehicle is armoured, but unarmed, and it does not count for victory. It does not stop under fire, so wait until the enemy cannot see the damaged tank, or cover it with smoke and the platoon's fire. If it is knocked out while towing, the tank stays where it was dropped.

## LOGPACs

A scenario can also bring a **LOGPAC** (logistics package) at a set time: `LOGPAC RECEIVED. REARMED.` or `REFUELLED.` The rounds and fuel arrive at once, wherever the platoon is. The scenario editor's supply points (<kbd>S</kbd>) and the RON file's `logistics` list set both up.

# Obstacles and breaching

Some scenarios put **obstacles** on the ground: anti-tank ditches, wire, abatis (felled trees), dragon's teeth and minefields, each a band along a line. Your own are on the map from the start in your colour; the enemy's appear in his colour once one of your units sees them (a ditch or wall from well over a kilometre, wire at a few hundred metres, buried mines only from about 50 m) or runs into them. Each carries its name (`AT DITCH`, `WIRE`, `MINES`), so colour is never the only cue.

| Kind | Tanks | Men on foot |
|---|---|---|
| **AT DITCH** | Stopped, unless the ditch is narrower than the tank's trench crossing and shallower than its step (most are not) | Slowed |
| **WIRE** | Drive through it, slowly | Stopped until a lane is cut |
| **ABATIS**, **TEETH** | Stopped | Slowed |
| **MINES** | Drive in at their peril: a strike usually immobilises a tank, sometimes destroys it | Not affected (only anti-tank mines are modelled) |

Routes are planned round the obstacles you know of. A platoon that meets one on its route halts short of it and reports (`1: OBSTACLE, MINEFIELD, GRID 0358 0121. BREACHING.`); what it does next is its **ON OBSTACLE** setting (under ON CONTACT, <kbd>C</kbd> then <kbd>O</kbd>, for the platoon now or for one leg of a plan):

- **BYPASS** (the default): it goes round if the way round is no more than about two and a half times the route it had left; otherwise `NO BYPASS. HOLDING SHORT OF OBSTACLE.`
- **BREACH**: a tank with a **mine plough** or **mine roller** (shown on its status card as `KIT`) drives to a point 100 m short of the obstacle and cuts a 4.5 m **lane** across it to 100 m past it, at about 9 km/h; the rest of the platoon halts and watches. A roller is wrecked after two mines. Then the platoon goes through the lane in column (`LANE OPEN AT GRID ... MOVING THROUGH.`). Platoons with a plough or roller, and platoons of engineers, breach by default. Engineer squads cut a lane by hand: wire in a couple of minutes, abatis in a quarter of an hour, a minefield at about 4 m a minute, and not while they are pinned down.
- **HALT**: it halts short and waits for orders.

Engineers also **build** obstacles. Select a platoon with engineer squads: the card's **ENG SMOKE** cell becomes **BUILD OBST** (<kbd>E</kbd>). Choose the kind (**WIRE** about 20 minutes per 100 m, **ABATIS** 30, a hasty surface-laid **MINEFIELD** 25), then click one end of the line and the other (or right-click the map: **BUILD OBSTACLE FROM HERE**). The squads walk to their stretches on the side they came from and work; the card shows `BUILDING OBSTACLE 40 %`, work stops while they are pinned down, and the platoon reports `5: WIRE COMPLETE, GRID 0452 0371.` when the band is on the map.

Engineer vehicles and other kits breach in their own way:

- A **line charge** (M58 MICLIC towed by a tank, or the Soviet UR-77) is fired from about 60 m short of the obstacle and clears 90–100 m of lane at once; a second charge extends it. The blast misses some mines, so if the platoon also has a plough or roller, that tank drives the lane to **proof** it before the platoon goes through.
- A **bridge layer** (M60 AVLB, MTU-72) lays its bridge over an anti-tank ditch or gap up to about 18 m wide in about 3 minutes. The bridge has a load class: tanks within it cross as usual, somewhat heavier ones (an M1A1 on the AVLB's class 60 bridge) make a **caution crossing** at walking pace, one at a time, and heavier still are refused. Once your force is across, select the platoon and press **RETRIEVE BR** (<kbd>E</kbd>, or right-click: **RETRIEVE BRIDGE**): the bridge layer drives to the nearer end, waits until nothing is on the bridge and takes it back up in about 10 minutes (`BRIDGE RECOVERED AT GRID ... READY TO LAUNCH.`), ready to lay it at the next gap. The ditch is closed again behind you.
- A **combat engineer vehicle** (M728 CEV, IMR-2) fills a ditch or pushes abatis and dragon's teeth aside with its dozer blade in about 10 minutes. The M728's 165 mm demolition gun fires at troops and the buildings they hold, never at tanks.

A platoon halted at an obstacle goes on by itself once a lane through it is open, whoever cut it. The plan branch condition **OBSTACLE** lets a plan switch to another route when the platoon meets one.

Obstacles are meant to be **covered by fire**: the defender watches them, and a breach under fire is costly. Do it as the manuals say: suppress the defenders (overwatch, artillery), obscure the breach with smoke, then reduce the obstacle and push through.

The computer's commanders do the same. An attacking commander that knows of an obstacle across its approach (seen, met, or **reported** in the briefing: recce has found it, and it is on the map from the start) and has a platoon with a plough, a roller or engineers plans a **deliberate breach**: the breach platoon goes for the point of breach with ON OBSTACLE: BREACH, the others wait hull-down about 500 m short of the obstacle and overwatch, smoke is called beyond the point of breach as the breach platoon closes, and its fire missions go first on the enemy covering the breach; the others follow through the lane once it is open (or after 15 minutes). A line charge goes first where the platoon has one, with its plough or roller proofing the lane; at a ditch the commander sends its bridge layer (or a CEV's blade) to make the lane, and the platoon with the right kit gets each lane. A defending commander picks the position that watches its own obstacles, has its engineers lay a minefield in front of the battle position while the enemy is still far off, fires a battery's **scatterable mines** across the enemy's approach once he is seen coming on, and calls fire first on any enemy held at its obstacles. An attacking commander with mine rounds fires one field on the flank of the objective where it sees the enemy, once it has taken the objective, to hold off a counter-attack.

In a quick battle with **SUPPORT** set for the defender, the minefield is laid on the attacker's route where the defence on the objective can see it, and bridges on that route are prepared for demolition, blown when the enemy comes within 600 m. A bridge is never prepared if blowing it would leave the attacker no way onto the objective (a ford or another bridge must remain).

**Bridges** carry a load class (MLC, shown when zoomed in on a bridge that has its own). A tank heavier than the class does not plan over it. A defender may have a bridge prepared for demolition: it is blown at a set time, on a code word, or when the enemy comes close, and the drill then plans round to another crossing.

::fig o-breach | crop=480,150,780,560 | w=70 | A plough tank's lane through a minefield (two lines), and the platoon going through it.

# Terrain analysis

## Line of sight (L)

Press **LOS** (<kbd>L</kbd>), click the observer point, then the target point. A green line means clear; a red line means **NO LOS**, with the range and bearing. A height profile of the ground between the points appears near the bottom of the screen.

::fig x-los | crop=600,100,670,590 | w=70 | NO LOS over 1.1 km at 0746 mils: the village blocks the line.

The observer's eye height is the selected vehicle's sight height (about 2.3 m for a tank); the target height is 2.4 m (a tank's turret roof). Trees, buildings and smoke are taken into account.

## Viewshed (V)

Press **VIEWSHED** (<kbd>V</kbd>) and click a point: everything visible from there (up to 3 km, at the selected vehicle's sight height) is shown green, everything hidden red. <kbd>V</kbd> or <kbd>Esc</kbd> clears it.

::fig x-viewshed | crop=0,30,1270,660 | w=90 | Viewshed from just south of 1st Platoon: the village and the low rise north of it hide the ground beyond (red).

Use the viewshed during planning to check a battle position: *can my tanks see the enemy's approach?* Then turn it around: from where the enemy will come, *can the enemy see my tanks?* The best positions see far but are seen little.

## Hull-down, turret-down and other positions

A tank behind a gentle crest can choose how much of itself to show:

<div class="diagram"><svg viewBox="0 0 640 145" width="600" xmlns="http://www.w3.org/2000/svg" font-family="IBM Plex Mono"><g transform="translate(0,0)"><line x1="0" y1="100" x2="150" y2="100" stroke="#7a6f55" stroke-width="1.5"/><rect x="20" y="86" width="44" height="14" fill="#5b7393"/><rect x="30" y="76" width="22" height="10" fill="#5b7393"/><line x1="52" y1="81" x2="80" y2="81" stroke="#5b7393" stroke-width="3"/><rect x="34" y="71" width="5" height="5" fill="#5b7393"/><text x="75" y="122" text-anchor="middle" font-size="11">EXPOSED</text><text x="75" y="136" text-anchor="middle" font-size="8.5" fill="#555">whole vehicle visible</text></g><g transform="translate(163,0)"><line x1="0" y1="100" x2="150" y2="100" stroke="#7a6f55" stroke-width="1.5"/><path d="M78,100 C88,86 100,86 112,86 C126,86 134,100 150,100 Z" fill="#d9d2c0" stroke="#7a6f55" stroke-width="1.2"/><rect x="20" y="86" width="44" height="14" fill="#5b7393"/><rect x="30" y="76" width="22" height="10" fill="#5b7393"/><line x1="52" y1="81" x2="80" y2="81" stroke="#5b7393" stroke-width="3"/><rect x="34" y="71" width="5" height="5" fill="#5b7393"/><line x1="150" y1="83" x2="0" y2="87" stroke="#a33" stroke-width="1" stroke-dasharray="4,3"/><text x="75" y="122" text-anchor="middle" font-size="11">HULL-DOWN</text><text x="75" y="136" text-anchor="middle" font-size="8.5" fill="#555">hull hidden, gun clear</text></g><g transform="translate(326,0)"><line x1="0" y1="100" x2="150" y2="100" stroke="#7a6f55" stroke-width="1.5"/><path d="M78,100 C88,73 100,73 112,73 C126,73 134,100 150,100 Z" fill="#d9d2c0" stroke="#7a6f55" stroke-width="1.2"/><rect x="20" y="86" width="44" height="14" fill="#5b7393"/><rect x="30" y="76" width="22" height="10" fill="#5b7393"/><line x1="52" y1="81" x2="80" y2="81" stroke="#5b7393" stroke-width="3"/><rect x="34" y="71" width="5" height="5" fill="#5b7393"/><line x1="150" y1="70" x2="0" y2="74" stroke="#a33" stroke-width="1" stroke-dasharray="4,3"/><text x="75" y="122" text-anchor="middle" font-size="11">TURRET-DOWN</text><text x="75" y="136" text-anchor="middle" font-size="8.5" fill="#555">only the sight looks over</text></g><g transform="translate(489,0)"><line x1="0" y1="100" x2="150" y2="100" stroke="#7a6f55" stroke-width="1.5"/><path d="M78,100 C88,62 100,62 112,62 C126,62 134,100 150,100 Z" fill="#d9d2c0" stroke="#7a6f55" stroke-width="1.2"/><rect x="20" y="86" width="44" height="14" fill="#5b7393"/><rect x="30" y="76" width="22" height="10" fill="#5b7393"/><line x1="52" y1="81" x2="80" y2="81" stroke="#5b7393" stroke-width="3"/><rect x="34" y="71" width="5" height="5" fill="#5b7393"/><line x1="150" y1="59" x2="0" y2="63" stroke="#a33" stroke-width="1" stroke-dasharray="4,3"/><text x="75" y="122" text-anchor="middle" font-size="11">HIDE</text><text x="75" y="136" text-anchor="middle" font-size="8.5" fill="#555">completely out of sight</text></g><text x="640" y="12" text-anchor="end" font-size="9" fill="#a33">THREAT →  (dashed: line of sight over the crest)</text></svg></div>

- **Hull-down:** only the turret shows over the crest. The tank can fire, and the enemy has a small target that is the most heavily armoured part of the tank. This is the ideal fighting position.
- **Turret-down:** only the commander's sight looks over. The tank can watch but not fire; it moves up a few metres to shoot.
- **Hide:** completely behind cover, waiting.
- **Exposed:** the whole vehicle is visible.

When a platoon occupies a battle position, each tank reports what it found. On the selection panel and status card the task reads **HULL-DOWN** (hull hidden, sight sees most of the threat area), **PARTIAL VIEW** (hull hidden, sight sees less than half of it), **TURRET-DOWN** (a turret-down order: hidden, the commander observing), **EXPOSED** (hull visible) or **MASKED** (the sight sees none of the threat area). Plenty of EXPOSED or MASKED means the battle position is on poor ground: move it; the platoon's report warns `MOST TANKS MASKED: NO FIELD OF FIRE` when more than half are masked.

**Gun depression** matters on reverse slopes: Western tanks can lower their guns about 9–10° below horizontal, Soviet-lineage designs only 4–6°. A position that works for an M1 may not work for a T-72.

# How the enemy fights

The enemy (and your own side under **AI CMD**, <kbd>F9</kbd> in the top bar, pressed twice to confirm; the result then lists **AI COMMAND** with the assists) is run by a commander AI that sees only what its side has reported, never the real positions. It works like a company commander with a short list of drills:

- **Choosing a course of action.** Before an attack it compares a **frontal** attack along its axis, an **envelopment** round the left or right flank, and a **bypass** of enemy positions it already knows on the way. Each is scored on how much of the final approach your positions (or the objective, if it knows nothing yet) can see, how long the route takes, whether it hits a flank, and its strength against what it has seen of yours. In defence it compares holding the **forward slope** it was given, falling back to a **reverse slope** behind the crest (when it is outnumbered or its forward slope is under artillery fire), and splitting its platoons **in depth**. The weights are in the doctrine pack (`coa`), with sources.
- **Re-planning.** While it is still marching, it re-scores every 30 s. A new contact on the route, losses or a better covered approach can make it switch, at most twice per task.
- **Plans, like yours.** Its orders are checkpoint plans: march legs in column, an assault position where the platoons wait abreast, then the assault onto the objective and a battle position there. With three or more platoons, one stays back in **support by fire**, about 1.8 km short of the objective, while the others assault. The assault starts on a code word (**COBRA**) once every platoon is in position, after a timeout, or as soon as it is fired upon. Carriers wait at the dismount point until the code word **TIGER** brings them up to consolidate. In the AAR and in replays its plans and code words read like yours.
- **Reconnaissance.** Its scouts stop at the first contact and watch it; they call the side's artillery onto what they see and report a way round it (`ENEMY AT GRID .., BYPASS VIA GRID ..`), which the main body can take as its bypass.
- **Towns.** Against a built-up objective its squads clear it block by block, a bound of about 250 m at a time, taking the buildings at each bound line before going on; its tanks follow in column one bound behind, a section overwatching each street junction, and never pass the infantry. Once the town is held and quiet, the squads remount. Tanks without infantry still keep out of built-up ground.

# How the simulation works

You don't need this chapter to play, but it explains *why* things happen. Every number below lives in the data files with its source and a confidence level, and the **DATABASE** screen shows them all.

## Seeing: detection and identification

Detection is **probabilistic over time**, not a simple "in sight / not in sight":

1. **Line of sight** is traced over the ground, including micro-relief, trees, buildings and smoke. Five heights on the target (tracks to sight head) give the *visible fraction*: a hull-down tank shows perhaps 30 %.
2. The sensor's resolution, magnification and range, the light, the atmosphere and the visible fraction give a number of **resolvable cycles** across the target. Using the **Johnson criteria**, about 1 cycle is enough to **detect** something, 4 to **recognise** it as a tank, and 6.4 to **identify** the type.
3. Detection happens after a random search time (the ACQUIRE model). It is much faster when the target **moves** (×1.5) or **fires** (×6, from muzzle flash and dust), and slower when the observer is moving (×0.5) or suppressed.

Each vehicle can have several sensors: the crew's eyes, periscopes, a day sight, image intensifiers or active infrared (older night sights, about 900 m), and **thermal imagers** (see heat, through darkness, dust and most smoke, but not fog). Thermal contrast dips for a while after sunrise and before sunset (**thermal crossover**). The sensors a vehicle has depend on the scenario date, because era is data: a 1987 tank has the sights of 1987.

## Reporting: from crew to map

A crew's detection becomes a **spot report** after 3–12 s (Western) or 5–20 s (Red), with some position error. Reports from several vehicles are fused into contacts. A contact nobody refreshes for a minute fades and shows `LKP` with its age; after three minutes it disappears. Your own vehicles are always shown exactly. (In this version there is no misidentification or friendly fire.)

## Shooting: the engagement sequence

A tank's gunnery is a timeline: traverse the turret, lay the gun, lase the range, let the fire-control computer solve, fire, observe, reload. Times depend on the vehicle's equipment and the crew. Each round's error is the combination of ammunition dispersion, ranging error, residual ballistic error, stabilisation, lead error against moving targets, crosswind and cant. It is sampled and compared with the target's *actual visible silhouette*, so a hull-down target really is harder to hit. Follow-up rounds correct for the first one's error.

The crew chooses its own target from its tracks, according to weapons control ({{ch:Posture}}), and the platoon spreads targets so fire is distributed. A crew that sees three rounds in a row hit without effect (armour too thick from that angle) shifts to another target if it has one, and may come back to the first after a minute. **ENGAGE** overrides all of this: an ordered crew stays on its target until that target is dead.

## Penetration and armour

- **Kinetic rounds** (APFSDS "sabot", APDS) punch through armour with a dense, fast rod. Penetration falls with range as the rod slows down; for long rods it follows the Lanz–Odermatt formula.
- **Chemical rounds** (HEAT shells and guided missiles) use a shaped-charge jet. Penetration doesn't fall with range, but composite armour is much more effective against them (the vehicle's CE factor).
- **Explosive reactive armour (ERA)** tiles on the front and sides explode outwards when hit. They remove most of a shaped charge's penetration, and the heavier modern types also degrade sabot rounds. Each tile works once.
- Armour is per face (turret front, hull front, sides, rear, roof) with the impact angle taken into account. **The sides and rear are far weaker than the front.**

## Damage

A penetrating hit can cause a **mobility kill** (M-KILL: can't move), a **firepower kill** (F-KILL: can't shoot), crew casualties, damaged sights, or a **catastrophic kill** (DESTROYED, often an ammunition fire). Non-penetrating hits can still damage sights and suppress the crew. A side is **combat ineffective**, and loses, when 70 % of its vehicles are out of action.

## Movement

Each vehicle's engine power, transmission, weight, track and soil give its speed on every slope and surface. Soft ground, steep side slopes, water deeper than the fording depth and buildings slow or stop vehicles. Rain lowers traction (**GOING SOFT** in the top bar), so vehicles are slower than their plans assume. Fuel is consumed and can run out.

## Time and determinism

The simulation runs at 20 steps per second. The same scenario, seed and orders always give exactly the same battle, which is how replays work.

# The database

The **DATABASE** (main menu, screen menu, or **DATA**/<kbd>I</kbd> on a selected vehicle) shows everything the simulation loads, in seven tabs: **VEHICLES**, **INFANTRY**, **AMMUNITION**, **TERRAIN**, **DOCTRINE**, **COMBAT MODELS**, **MODULES** (the workshop's, with where each module's numbers come from and what it fits).

::fig database-ammo | crop=0,100,1600,710 | pins=1@200,121;2@1527,263;3@1527,397;4@600,530;5@800,121 | The ammunition tab.

| | |
|---|---|
| <span class="pinref">1</span> | Tabs (<kbd>←</kbd>/<kbd>→</kbd> or <kbd>1</kbd>–<kbd>7</kbd>) |
| <span class="pinref">2</span> | Every value has a **confidence**: **HIGH**, **MED**, **LOW** or **EST** (estimate). Hover a value to see its source and notes at the bottom |
| <span class="pinref">3</span> | **CALC** values are computed with the simulation's own formulas: velocity, flight time, drop and penetration by range |
| <span class="pinref">4</span> | "Defeats frontal armour of": the range out to which this round penetrates each vehicle's turret and hull front |
| <span class="pinref">5</span> | **IN SERVICE ALL** or a year: filter by what exists at a date (from the screen menu it starts at the scenario's year) |

On the VEHICLES tab each sheet starts with a **silhouette**: side and top profiles drawn from the hull dimensions (the data holds no turret position, so the turret is the part above the hull roof; schematic, with a 5 m scale bar). <kbd>C</kbd> or **COMPARE** pins the selected vehicle: every other vehicle's sheet then shows the pinned one's values in a second column (amber where they differ) and its outline over the silhouette. COMBAT MODELS also has **RADIOS**, **JAMMERS** (with direction finding) and **RADARS** sheets.

Use it to answer practical questions: *Can my 105 mm sabot kill a T-72B from the front? At what range?* (The defeat table ignores ERA and doesn't stop at the round's maximum range, so treat the longest ranges with care.) The **DOCTRINE** tab shows each side's formations, spacings, report delays and engagement ranges; **COMBAT MODELS** explains detection, penetration, damage, smoke, weather, artillery and suppression.

::fig database-doctrine | crop=396,150,1164,380 | w=90 | The doctrine tab for GENERIC OPFOR, with its formation diagrams.

**Doctrine mods.** National doctrines are data, not code: a folder `data/mods/<mod>/doctrine/<pack>/` with a `doctrine.ron` (and an `orbat.ron` for quick battles) adds a pack to the DOCTRINE tab, the quick battle's SIDE list and the scenario editor. The game ships one as an example, **SOVIET 1985**: the generic OPFOR with the attack from the march (platoons barely wait for each other at the assault position), heavier fire missions and T-64B and T-80B tanks first. `data/mods/README.md` says how to write one.

# Operations

**OPERATION** (main menu) fights one force through a chain of generated battles. You start with two tank platoons and a mechanised platoon, green crews, in the year you choose (fixed once the first battle is fought). Each **NEXT BATTLE** is a quick battle the generator lays out: the missions follow an operation's course (defend, delay, defend against waves, attack, recon in force, attack, then the attacks repeat) over the `demo`, `uplands` and `town` maps in turn. Before each battle you can change that: **NEXT MISSION** (<kbd>M</kbd>) skips ahead to the course's following mission (the operation then goes on from there), and **MAP** (<kbd>P</kbd>) picks the ground.

What happens to your vehicles stays. A vehicle destroyed is lost; one immobilised or with its gun knocked out goes for repair and misses the next battle; one replacement comes up after each battle, to the platoon that lost the most. A platoon takes the field with what it has ready. The crews learn, platoon by platoon: green until a platoon has fought a battle, trained after one, veteran after three; a platoon that sits a battle out in repair falls behind the others. The enemy is worn down too: what it loses (a damaged vehicle counts half) comes off the strength it brings to the next battle, and its replacements make up 15 % a battle, between half and full strength (**ENEMY STRENGTH** on the screen). Each battle opens with its briefing (enemy, mission, time; **BRIEFING** in the <kbd>Esc</kbd> menu shows it again). At the end of a battle, **CONTINUE OPERATION** hands the result back; leaving a battle any other way does not count it, and **NEXT BATTLE** fights it again. **NEW OPERATION** starts afresh. The operation is saved next to the options file (`operation.ron`).

::fig operation | crop=0,0,820,400 | The OPERATION screen before the first battle, with NEXT MISSION switched to skip ahead to the delay.

The roster shows each platoon's vehicles: `O` ready, `R` in repair, `×` lost, and its crews' level.

# Typed orders

<kbd>/</kbd> opens an order line over the radio log: type an order as you would send it and press <kbd>Enter</kbd> (<kbd>Esc</kbd> cancels). It is only another way to give the orders the buttons give: the line becomes the same command, goes over the same radio with the same delay, and the radio echoes it back in brevity form (`TO 2: OCCUPY BP GRID 041 033, FACING 0800 MILS, HULL-DOWN.`). A line the game cannot read is refused with the reason (`ORDER NOT UNDERSTOOD: NO PLATOON 9`).

| Order | Example |
|---|---|
| `<platoon> MOVE [TO] <grid> [IN <formation>] [TRAVELING / OVERWATCH / BOUNDING]` | `1 MOVE TO 038 033 IN WEDGE` |
| `<platoon> OCCUPY [BP] <grid> FACING <direction> [HULL-DOWN / TURRET-DOWN] [RADIUS <m>]` | `2 OCCUPY 041 033 FACING NE` |
| `<platoon> HALT`, `RESUME`, `SMOKE`, `BREAK CONTACT`, `DISMOUNT`, `MOUNT`, `RESUPPLY` | `3 HALT` |
| `<platoon> WEAPONS HOLD / TIGHT / FREE`, `FORMATION <formation>` | `1 WEAPONS HOLD` |
| `<battery> FIRE [HE / SMOKE] [AT] <grid> [<volleys>]` | `ARTY 1 FIRE SMOKE AT 040 034 2` |
| `CODE WORD <word>` or `SEND <word>` | `CODE WORD HAMMER` |

A platoon is its callsign as in the roster (`1`, `2`, `3-D`; `PLT 2` and `2ND` work too), or `ALL`. A grid is `EEE NNN` (100 m) or `EEEE NNNN` (10 m), with or without the word `GRID`. A direction is a compass point (`N`, `NE`, `SSW` ...), four digits in mils (`0800`), or degrees (`45 DEG`). Formations: `COLUMN`, `STAGGERED COLUMN`, `WEDGE`, `VEE`, `LINE`, `ECHELON LEFT`, `ECHELON RIGHT`.

# After-action review and replays

After a battle (or at any time, <kbd>F8</kbd>), the **after-action review** replays the battle with ground truth: every vehicle of both sides where it really was, every shot as a line from shooter to target, and per-side statistics: rounds fired, hits, kills, losses, time of first contact report and hits by range band, and friendly-fire hits when the fratricide option is on.

| Control | Effect |
|---|---|
| <kbd>Space</kbd> | Play / pause |
| <kbd>←</kbd> / <kbd>→</kbd> | Jump 10 seconds |
| Drag the timeline | Scrub; tick marks show events and code words |
| <kbd>Ctrl</kbd>+<kbd>R</kbd> | Save a replay to `replays/replay-<scenario>.ron` next to `settings.cfg` (the radio line shows the full path) |
| <kbd>F8</kbd> | Back to the game |

Questions to ask in the AAR: *Who saw whom first, and from where? Which of my positions never fired? Where did my losses come from: front, flank or artillery?* Most lessons are about the first minute of contact.

The map also shows the **graphics** each side had drawn at the moment you are looking at (phase lines, objectives, TRPs, battle positions); the enemy's carry his side's name.

A replay file holds the scenario, the seed and your orders. `tanks-headless replay --file replay-….ron` re-runs it and checks that it reproduces exactly; `client --aar-replay replay-….ron` re-runs it in a few seconds and opens the review on it, with a line under the heading saying whether the end state matches the recording.

# The editors

## Scenario editor

**SCENARIO EDITOR** on the main menu opens a scenario on its map. You can place, drag, rotate and remove units, make new platoons, choose vehicle types (only those in service at the date), place objectives, and set the date, time, weather, fire support and victory conditions.

The panel on the left has ten pages in two rows of tabs (<kbd>1</kbd>–<kbd>9</kbd>, <kbd>0</kbd> or click the tab). Each row is a value: click it or its **+** for the next value, **-** for the previous one. From the keyboard, <kbd>PgUp</kbd> / <kbd>PgDn</kbd> move the highlight over the rows and <kbd>-</kbd> / <kbd>=</kbd> step the highlighted one.

| Page | Rows |
|---|---|
| **1 UNITS** | Side, doctrine pack, tech year (pretend the side lives in another year), vehicle type, squad type, platoon; ammo and fuel of the selected vehicle at the start, in 10 % steps (`FULL` = a full load; for a unit that has already fought); **KIT**: the selected tank's mine plough or roller (only kits that fit it and are in service at the side's year) |
| **2 TIME / WX** | Year, month, day, start time (30 min steps), weather preset (clear, haze, overcast, rain, fog, dust), wind direction and speed (drifts smoke), latitude, moon. **Weather changes** during the battle: **ADD WX CHANGE** adds one 30 minutes after the last, **WX CHANGE** selects, **CHANGE AT** (15 min steps), **CHANGE TO** (the preset from then on), **NEW WIND FROM** / **NEW WIND** (SAME keeps the wind). A change takes effect at once and is reported on the radio (`WEATHER: FOG, VISIBILITY 250 M.`). Below: visibility, sun elevation and light at the start, and the schedule |
| **3 FIRES** | The side's batteries: <kbd>B</kbd> places one at the cursor, LMB selects and drags it, <kbd>Del</kbd> removes it; rows pick the battery, its type, its HE and smoke stock and its **RESTOCK LOADS** (basic loads in the trains). The selected battery shows its minimum and maximum range |
| **4 VICTORY** | On / off, time limit, the objective the attacker must seize (alone on it for 2 minutes), the attacking side, and the share of its vehicles at which a side loses |
| **5 OBST** | The side's obstacles: <kbd>X</kbd> at one end and <kbd>X</kbd> again at the other places a band, LMB selects and drags it, <kbd>Del</kbd> removes it; rows set the **KIND** (ditch, wire, abatis, dragon's teeth, minefield), the **MINES** type and **DENSITY** of a minefield (mines per metre of front: about 0.5 disrupts, 1.0 turns, over 1.1 blocks) the **WIDTH** of the band, and **REPORTED** (**YES**: the other side knows the selected obstacle from the start, as if recce had found it). **Demolitions**: <kbd>D</kbd> puts a charge at the cursor (put it on a bridge: the bridge nearest it is blown); rows set when: **BLOW AT** a time, **BLOW ON WORD** (the doctrine's code words), **ENEMY WITHIN** a distance. It fires at the first trigger met; none set means never |
| **6 TEXT** | Click a row and type: the **scenario name**, the side's **name**, an **objective** (select it, or click it on the map) and its **name** (the victory condition and AI tasks that name it follow), and the **BRIEFING** (Enter breaks a line, <kbd>Ctrl</kbd>+<kbd>Enter</kbd> keeps it). Enter keeps a one-line field, <kbd>Esc</kbd> drops the edit, a click elsewhere keeps it, <kbd>Ctrl</kbd>+<kbd>V</kbd> pastes |
| **7 COMMS** | **Jammers**: <kbd>J</kbd> places one at the cursor; rows set its class (by the side's year) and when it is **switched on** (from the start, on first contact, or 5 to 60 minutes in); the selected one shows its radius. **Direction finders**: <kbd>F</kbd> places a listening station (a `DF` callsign; two are needed for a fix); the selected one shows how far it hears. **Radars**: <kbd>K</kbd> places a weapon-locating radar facing the first objective; rows set its **RADAR CLASS** (by the side's year) and **SECTOR CENTRE** (15° steps); the selected one shows its sector out to its range. **FRATRICIDE** and **POSITION LAG**: the scenario's realism options |
| **8 LOGI** | **Re-arm events**: an off-map LOGPAC at a time. Add or remove an event, then set its time, side, kind (re-arm, refuel, battery rounds), target (all platoons, one platoon, or a battery) and amount |
| **9 CARGO** | The selected supply truck: **CARGO** toggles the type's default fill and a custom one; then fuel, smoke salvos, and the rounds of each type |
| **0 AI** | The side's **commander AI tasks**: add a task, choose its **mission** (attack along an axis to an objective, defend a battle position with alternates and an optional counter-attack, recon, reserve), the **platoons** that carry it out, **start** time and **release on contact** (with a latest time). On the map <kbd>A</kbd> adds an axis point, <kbd>B</kbd> puts the battle position and <kbd>N</kbd> adds an alternate position, all at the cursor; the radius and facing are rows. The panel warns about a task with no platoon or axis and platoons with no task |

::fig g-scened-wx | crop=0,30,360,535 | w=45 | The TIME / WX page: fog at dawn, with the visibility and light it gives, and the rows for weather changes during the battle (none here).

::fig g-scened-fires | crop=0,30,1240,860 | w=80 | The FIRES page: the selected battery and its minimum range ring.

Anything that would stop the scenario from starting (a side with no units, a vehicle or battery not in service at the side's year, a victory objective that no longer exists) is listed in red in the panel.

::fig g-scened | crop=0,0,1600,900 | w=90 | The scenario editor on HOLD THE VILLAGE.

| Key | Action |
|---|---|
| <kbd>P</kbd> | Place a unit at the cursor |
| <kbd>I</kbd> | Place a squad at the cursor (over a carrier: aboard it) |
| <kbd>S</kbd> | Place a supply point at the cursor |
| LMB / drag | Select / move a unit |
| <kbd>R</kbd> | Rotate 45° |
| <kbd>Del</kbd> | Remove |
| <kbd>Tab</kbd> | Switch side |
| <kbd>V</kbd> | Next vehicle type (in service at the date) |
| <kbd>N</kbd> | New platoon |
| <kbd>O</kbd> | Objective at the cursor; <kbd>[</kbd> <kbd>]</kbd> radius |
| <kbd>Y</kbd> / <kbd>U</kbd> | Year −/+ |
| <kbd>T</kbd> | Start time +30 min |
| <kbd>B</kbd> | Battery of the side at the cursor |
| <kbd>X</kbd> | Obstacle: first end, then second end |
| <kbd>D</kbd> / <kbd>J</kbd> | Bridge demolition / jammer at the cursor |
| <kbd>F</kbd> / <kbd>K</kbd> | Direction-finding station / weapon-locating radar at the cursor |
| <kbd>1</kbd>–<kbd>9</kbd>, <kbd>0</kbd> | Panel page |
| <kbd>PgUp</kbd> / <kbd>PgDn</kbd>, <kbd>-</kbd> / <kbd>=</kbd> | Highlight a row, step its value |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save as `data/scenarios/<id>-custom.ron` |
| <kbd>F9</kbd> | Play test, and back |

Phase lines, TRPs and contingencies are not part of a scenario: you draw them in the game.

## Terrain editor

**TERRAIN EDITOR** edits a map's authoring package. The map re-bakes in the background after each change.

::fig g-terrained | crop=0,0,1600,900 | w=90 | The terrain editor on the demo map.

| Key | Tool |
|---|---|
| <kbd>1</kbd>–<kbd>4</kbd> | Raise, lower, smooth, flatten (LMB paints; <kbd>[</kbd> <kbd>]</kbd> radius, <kbd>-</kbd> <kbd>=</kbd> rate) |
| <kbd>5</kbd> / <kbd>6</kbd> / <kbd>7</kbd> | Draw river / road / forest: LMB points, <kbd>Enter</kbd> finish, <kbd>Backspace</kbd> undo point |
| <kbd>8</kbd> | Building: LMB centre, LMB end of the long axis |
| <kbd>9</kbd> | Bridge: LMB one end, LMB the other (along a road over water); <kbd>-</kbd> <kbd>=</kbd> step its military load class (MLC 20–80) |
| <kbd>0</kbd> | Settlement: LMB the points of a polygon, <kbd>Enter</kbd> fills it with streets and blocks (the street stage of the market-town generator, kept inside the polygon; it replaces the streets and buildings the area held; undo restores them) |
| <kbd>Del</kbd> | Delete the feature under the cursor |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo / redo |
| <kbd>B</kbd> | Bake now |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save |

Scenarios on the map use the saved version the next time they start. Maps are stored as GeoTIFF and GeoJSON, so they can also be edited in QGIS.

## Real places

`tanks-headless import` makes a map of a real place from an elevation model (GeoTIFF tiles, such as a national 1 m lidar terrain model or the 30 m Copernicus one) and an OpenStreetMap extract: roads, streams, lakes, forests with their leaf type, buildings with their height or storeys, railways, hedges, power lines and fords. A land-cover raster (ESA WorldCover) fills what OpenStreetMap leaves blank, and a canopy-height raster or a surface model gives each forest its measured height. The result is an ordinary map: open it in the terrain editor to fix things up, and it appears in the quick-battle **MAP** row as **IMPORTED**. On a map of four kilometres the generator closes the start positions to between 1.2 and 2.5 km from the objective. `docs/TERRAIN.md` §7 has the command, a worked example and the licences (OpenStreetMap data needs its attribution when you share the map).

# For tinkerers

- **Data files.** Vehicles, rounds, doctrine, weather, smoke, artillery, terrain and scenarios are plain-text RON files under `data/`. Every number has a `source` and a `confidence`. Vehicles carry their real designations; each sheet names the exact variant modelled.
- **Doctrine packs** (`data/doctrine/<pack>/doctrine.ron`) set formations, spacing, bound length, report and order delays, engagement range, drills, code words and march speeds. A scenario assigns a pack to each side.
- **`tanks-headless`** generates, imports and bakes maps (`gen`, `import`, `bake`), renders map images (`render`), runs scenarios with both sides computer-controlled (`run --scenario … --seed n --summary` prints one CSV line with the winner and losses), runs gunnery duels (`duel`), and verifies replays (`replay`).

# Quick battles and the workshop

**QUICK BATTLE** builds a battle from a few choices instead of a scenario file. It is the quickest way into a fight, and with **RUN BATCH** it is also a what-if tool: play the same battle many times, computer against computer, and see what a change does.

::fig quick | crop=0,0,1600,900 | The quick-battle setup. Left: the battle, support and assists. Middle: your force, the enemy, realism and batch size. Right: the generated preview and briefing.

## Setting up

Every row works like the scenario editor's: click or <kbd>→</kbd>/<kbd>=</kbd> for the next value, right click or <kbd>←</kbd>/<kbd>-</kbd> for the previous one, <kbd>↑</kbd>/<kbd>↓</kbd> to move between rows.

| Row | Meaning |
|---|---|
| **MISSION** | **ATTACK** a defended objective, **DEFEND** one, a **MEETING ENGAGEMENT** where both sides advance on it, **RECON IN FORCE** against a thin screen that falls back, **DELAY** (you start forward of the objective against about four times your strength, fall back and hold it), or **DEFEND AGAINST WAVES** (the enemy's second echelon comes a third of the battle after the first) |
| **MAP**, **SEED** | A built-in map (or one imported from real-world data on this computer, marked **IMPORTED**), and the number that drives where the objective and the axis fall and every random roll of the battle. The same setup and seed give the same battle |
| **MAP** (NEW ... MAP), **MAP SEED** | Past the built-in and imported maps the list offers a new map from each terrain recipe (rolling farmland, wooded uplands, river valley, market town). **MAP SEED** picks which one: each seed is a different map from the same recipe, generated and baked the first time (a few seconds; it is then kept in `data/maps/gen-<recipe>-<seed>`) |
| **YEAR**, **MONTH**, **TIME OF DAY**, **WEATHER** | The year decides what exists: vehicles, rounds, sights, reactive armour. Dawn and dusk follow the sun for the month |
| **TECH YEAR** | Lets one side live in another year, the honest way to ask for an anachronism (a 1995 tank in a 1985 battle) |
| **CREWS** | **TRAINED** is the vehicle data as written. **GREEN** crews lay about 30 % slower, aim about 30 % worse and spot later; **VETERAN** crews about 15 % better (`data/combat/crew.ron`, after Scribner et al. 1986). In a 1985 M1 against T-72A duel at 1-2 km the M1 wins about 78 % with both trained, 87 % veteran against green, 70 % green against veteran |
| **PLATOON 1–4** | Platoon type (tank, mechanised with squads, scouts) and vehicle. **AUTO** is the side's standard vehicle for the year; you may pick any vehicle of the class in service that year, including the other side's, or a configuration from the workshop |
| **STRENGTH**, **MIX** | The enemy's size against yours. **DOCTRINAL** uses the planning ratio for the mission (an attacker wants 3:1 against a prepared defence, FM 3-90-1); **WEAK**, **STRONG** and **EVEN** move it. The mix is tanks, mechanised or combined arms (with a recon element ahead when the enemy attacks) |
| **TANKS**, **MECHANISED** | The enemy's vehicle for those platoons, **AUTO** or your choice |
| **SUPPORT** | Artillery for either side, air support, for whichever side defends a minefield on the attacker's route and bridges on it prepared for demolition (see Obstacles and breaching), and **COUNTER-BATTERY RADARS**: each side gets the weapon-locating radar its order of battle has in service at its year, behind its start and facing the enemy ({{ch:Fire support}}); and **ENGINEERS**: each side gets an engineer platoon (engineer squads in two carriers) and, by year, mine ploughs, rollers and a line charge on its first tank platoon. In the attack they breach a minefield the commander finds on the way, the line charge first and a plough proofing its lane; in the defence the engineers lay a minefield in front of the position |
| **ENGINEERS** | For either side: an engineer platoon (two carriers with engineer squads) and breaching kits on the first tank platoon by year (Blue from 1985 a line charge, a plough and a roller; Red a plough and a roller). The computer's commander uses them for its breach |
| **ASSISTS** | **FAST REPORTS** (your reports and orders take the doctrine's shortest delay), **FULL RESUPPLY** (an unlimited supply point behind your start), **SHORT BATTLE** (20 minutes, the forces closer). Assists never show you anything your crews have not reported, and every briefing and result lists them |

**L** or the small box at the left of a row locks it; **RANDOMISE** (<kbd>R</kbd>) rolls every unlocked row. The preview generates the battle in the background as you change rows: the objective, your start (blue) and an arrow for the enemy's direction, with the briefing below. The enemy's positions are for you to find out. **START** (<kbd>Enter</kbd>) opens the game in the planning phase, as a scenario does. **SAVE SCENARIO** writes the generated battle to the scenario list (as `<ID>-CUSTOM`), where the scenario editor can change it.

The generator picks the objective among settlements, road junctions and crests near the middle of the map, an axis with open ground at both ends and a route onto the objective, and writes the computer's plan: an attacker sends its recon ahead and releases the main body on contact; a defender holds a position on the objective's forward edge with an alternate behind it, counter-attacks if pushed off, and keeps a reserve when it has three platoons or more.

## The what-if batch

**RUN BATCH** (<kbd>B</kbd>) plays the generated battle **RUNS** times, computer against computer, changing only the dice. It runs in the background on several processor cores; a 45-minute battle takes a few seconds per run. The panel then shows wins, draws, vehicles lost, the exchange ratio, hit rates, the mean length and losses by vehicle type. **KEEP AS BASELINE** (<kbd>K</kbd>) holds the result; change one row (the year, the ERA on the enemy's tanks, your gun) and run again to see both side by side. **EXPORT CSV** (<kbd>X</kbd>) writes one row per run and side to `batch.csv` next to the options file.

<div class="tip" markdown="1">
Batches answer questions like "does Kontakt-5 class armour change how a 1993 M1A1 defence goes?" or "is the 120 mm gun worth having fewer rounds on the first M1?". The numbers are only as good as the data and the computer's tactics: the computer is a competent but plain commander, and you will usually do better.
</div>

## The workshop

**WORKSHOP** configures a vehicle. From the setup, <kbd>W</kbd> opens it on the platoon your cursor is on, and **USE IN PLATOON** puts the result there.

::fig workshop | crop=0,0,1600,900 | The workshop: the configuration on the left, the resulting vehicle's data sheet on the right.

| Row | Meaning |
|---|---|
| **BASE VEHICLE**, **YEAR** | The vehicle to start from, among those in service that year |
| **NAME** | Type a name; a configured vehicle appears as `NAME (BASE)` |
| **FITS** | **HISTORICAL**: only what the sources show fitted to this vehicle. **WHAT-IF**: also fits the data explains as plausible (each says why in the database's **MODULES** tab) |
| **MAIN GUN**, **SIGHTS**, **FIRE CONTROL**, **ARMOUR**, **ERA**, **POWERPACK** | The module in each slot. **STOCK** is the vehicle as built |
| Round rows | How many of each round the gun takes; <kbd>Shift</kbd> steps by five. The racks limit the total (the **RACKS** line) |
| **DUEL OPPONENT** | An enemy vehicle in service that year. **DUEL** (<kbd>F5</kbd>) puts your configuration against it on open, flat ground, front on, both crews firing, 40 times at each of 1, 2 and 3 km; the line under the rows reads `1 KM 80/20` for 80 % won and 20 % lost (the rest: neither knocked out in two minutes) |

A module is not invented data: it is a slot taken from another vehicle's file (the M1A1's 120 mm gun, the T-90A's Kontakt-5 class ERA), with its sources. Only its installed mass is new, and it changes the vehicle's weight and so its power-to-weight, ground pressure and bridge load class. Dates are never stretched: a module or round not yet in service in the year is not carried, and a configuration is in service only when its base and every module are. Use the side's **TECH YEAR** for anachronisms.

The sheet on the right is the database's vehicle sheet for the configured vehicle, with each value's source and the derived (CALC) values, including the range at which every round in the game defeats its front armour. Configurations are saved in a `configs` folder next to the options file, one small text file each, and travel inside saved scenarios and replays.

## After the battle

The mission-end panel of a quick battle adds a score summary (vehicles lost by each side, the exchange ratio, rounds fired, the length and any assists) and three buttons: **REMATCH** plays the same battle again, **NEW SEED** the same setup with the next seed, and **SETUP** returns to the setup screen.
