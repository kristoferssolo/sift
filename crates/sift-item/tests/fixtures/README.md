# Item text fixtures

Clipboard item texts for `sift-item` tests, one item per file. The directory
names the game the text is parsed for.

## Sources

| Files | Source | License |
| --- | --- | --- |
| `poe2/ee2-*.txt` | [Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2) `renderer/specs/Parser/items.ts` at commit `a025aebee21c7cda8076186806df482bba791204`, one file per `TestItem`, text unchanged | MIT, Copyright (c) 2020 Alexander Drozdov; see `THIRD-PARTY-NOTICES.md` |
| every other file | Written by hand for Sift from the documented clipboard format ([R7](../../../../docs/research/07-poe-data-trade.md) section 2.1), not captured from the game | `MIT OR Apache-2.0`, like Sift |

Hand-written texts use plausible values but are not game captures; replace
them with self-captured texts as captures become available. Files named
`synthetic-*` deliberately use labels the game does not print, to test
fallbacks.

Some files exercise normalization on purpose: `poe2/crlf-skill-gem.txt` uses
CRLF line endings and a blank line inside a section, and
`poe1/vaal-skill-gem.txt` and `poe2/crlf-skill-gem.txt` contain U+200B.
`.gitattributes` keeps Git from rewriting line endings.

Never add fixtures from Scalpel (AGPL-3.0), even with attribution.
