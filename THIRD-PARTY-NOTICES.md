# Third-party notices

Sift ports logic from the MIT-licensed projects below where noted in the source. Each ported module names its origin in a header comment.

No third-party code has been ported yet. Entries are added in the PR that ports code, with the project, license, copyright line and the Sift paths that contain derived code.

## Derived game data

Grinding Gear Games owns the game data in the English bundles under
`crates/sift-data/bundles`. Sift extracts selected fields from
[repoe-fork exports](https://repoe-fork.github.io/). The
[MIT license](https://github.com/repoe-fork/repoe-fork/blob/master/LICENSE.md)
covers the extraction code only. Sift follows the community practice of
Scalpel, Awakened PoE Trade, Exiled Exchange 2 and Path of Building.
Sift will remove or replace the data at Grinding Gear Games’ request.
