# Trade id tables

The `sift-data` bundles join trade stats to stat descriptions by text, so a
description can list two trade ids of one group, such as the global
`# to Spirit` and the body armour rune `# to Spirit` of PoE2. The matcher
would then report the line as ambiguous. These tables name the trade stat
number (the digits of `explicit.stat_<number>`) that each affected game stat
owns. The index keeps, within a group, only the ids the description's stats
own; a group the tables do not cover stays ambiguous.

Each row is `<game stat id>\t<trade stat number>`. Lines starting with `#`
are comments.

## Sources

| File | Source | License |
| --- | --- | --- |
| `poe2-trade-ids.tsv` | [Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) `renderer/public/data/en/stats.ndjson` at `a025aebee21c7cda8076186806df482bba791204` | MIT, Copyright (c) 2020 Alexander Drozdov; see `THIRD-PARTY-NOTICES.md` |
| `poe1-trade-ids.tsv` | [Awakened PoE Trade](https://github.com/SnosMe/awakened-poe-trade) `renderer/public/data/en/stats.ndjson` at `038ff623408d164779df060ea067bf66323ef439` | MIT, Copyright (c) 2020 Alexander Drozdov; see `THIRD-PARTY-NOTICES.md` |

## Derivation

1. Decode the embedded bundle for the game and list every description whose
   trades hold more than one id in some group.
2. PoE2: Exiled Exchange 2 records carry the game stat id (`id`) with its
   trade ids, including records nested under `resolve`. For each stat of an
   affected description, keep the record's trade numbers that are among the
   description's duplicates, when that is a strict subset.
3. PoE1: Awakened PoE Trade records carry no game stat ids. Normalize each
   record matcher string and each description template the same way
   (markup removed, numbers and placeholders as `#`, lowercase), match them,
   and keep the record's trade numbers that are a strict subset of the
   description's duplicates, for every stat of the description.

Regenerate the tables whenever the bundles change. 105 PoE1 and 3 PoE2
duplicate templates have no entry yet; most are map, league and legacy
stats.
