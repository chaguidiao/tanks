# Vehicle side views

One file per drawing, shown on the vehicle's DATABASE sheet. Display only: the simulation never reads them.

- **Every picture carries a disclaimer in the client**: an estimate from public sources, not to scale and not an accurate model of the vehicle.
- **Side view only.** Public drawings are mostly side views, and a top view cannot be derived from one, so none is drawn.
- **No reliable reference, no drawing.** The vehicle's sheet then shows its numbers alone.

## Format

Metres; x forward from the hull rear, z up from the ground. `outline` (hull first, then turret, running gear, gun), `detail` (secondary lines), `wheels` and `rollers` (circles; `top` = hidden by the skirt above that height). `shows` says what the reference shows when that is narrower than the vehicle's name. `source`, `confidence` and `notes` as in the other data files.

## How a drawing is made

1. Find a true side view of the same type in a public source (`docs/REFERENCES.md`). Not a perspective view, a photograph, or a related variant that looks different.
2. Scale it on the published hull length, then compare what that did not fix: roof or overall height, and the reach of the gun ahead of the hull. More than about 8 % off: no drawing.
3. Draw our own simplified lines over it and write them in metres. Source artwork is measured, never copied into the repository.

## Left out after checking (2026-12-25)

| Vehicle | Why |
|---|---|
| T-90A | the reference shows the early T-90 with the cast turret |
| T-55AM | the reference shows the T-55AMV, with reactive armour, at low resolution |
| Type 59 | the reference shows the Type 59-II with the 105 mm gun |
| Type 85-IIAP | gun reach and height do not agree with the hull length |
| Leopard 1A3, 1A5, 1A2 | the reference shows the 1A1A1 |
| Warrior | too low a resolution to measure |
| Merkava, M978, IMR-2, BRM-3K and others | no usable source, another variant, or conflicting dimensions |
