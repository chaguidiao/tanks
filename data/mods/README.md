# Mods

A mod is a folder `data/mods/<mod>/` laid out like `data/`. Today a mod can add **doctrine packs**:
`data/mods/<mod>/doctrine/<pack>/doctrine.ron` and, for quick battles, `orbat.ron` beside it. They
load after the built-in packs (mods in name order); a pack id already taken is an error.

National doctrines are packs, never code (DESIGN.md decision #5). Start from a built-in pack
(`data/doctrine/generic-opfor` or `western-combined`), change what the national doctrine does
differently, and give every changed number a `source` and `confidence` like the rest of the data.
`soviet-1985` is the example: the generic OPFOR with three marked differences (`SOVIET-1985:`).

A pack that only fields a different force keeps another pack's doctrine unchanged: put an
`inherit.ron` (`id`, `name`, `base`, `source`) in place of `doctrine.ron`, and the `orbat.ron`
beside it. `base` is a built-in pack or a mod pack loaded earlier. The national packs (`germany`,
`france`, `united-kingdom`, `israel`, `china`, `turkey`, `pakistan`, `iran`, `russia`, `korea`,
`japan`, `sweden`, `italy`, `poland`, `ukraine`, `india`) are built this way:
each is its base pack's order of battle with a national tank platoon. `russia` and `china` also
carry their own `doctrine.ron` (TODO NAT6): the generic OPFOR with the differences ATP 7-100.1 and
ATP 7-100.3 describe, marked `RUSSIA:` / `CHINA:`.

A pack appears in the quick battle's SIDE list (with its order of battle) and can be named in a
scenario side's `doctrine:`.
