# Labelled stat lines

`labelled.tsv` holds 200 modifier lines, 100 per game, each labelled with
the trade stat id the matcher must return. `tests/accuracy.rs` requires at
least 98% agreement and prints every miss.

Columns: game, modifier source, item class, rarity, affix name (`-` when
none), line text (`\n` joins multi-line stats) and expected trade stat id.

## Sources

- 115 lines come from the `sift-item` fixture corpus
  (`crates/sift-item/tests/fixtures`), with the class, rarity and source of
  their item. Exiled Exchange 2 fixtures are MIT; see
  `THIRD-PARTY-NOTICES.md`.
- 85 lines are written by hand for Sift from the stat description
  templates in the `sift-data` bundles, to cover local and global stats,
  `reduced` wording, crafted, fractured, implicit, enchant, rune,
  desecrated and corruption sources, literal numbers and multi-line stats.

## Labels

Every label is a trade stat id present in the `sift-data` bundle for that
game. Labels were checked by an independent labeller that matches the line
against regexes built from trade stat texts (not description templates),
and by hand against the bundle where that labeller cannot decide
(`reduced` wording, trade texts shared by several stats). Where the bundle
lists several ids for one text, the label follows Exiled Exchange 2 (PoE2)
or Awakened PoE Trade (PoE1); see `../../data/README.md`.

PoE2 local weapon and armour stats carry the trade ids the bundle joins to
them, which are the global ids; see the A3 notes in the pull request.
