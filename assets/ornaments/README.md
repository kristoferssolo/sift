# Sift ornaments

Original SVG art for the Reliquary frame ([`docs/design/mocks/d1/reliquary/index.html`](../../docs/design/mocks/d1/reliquary/index.html)). The geometry is the mock's own; it contains no third-party or Grinding Gear Games material.

`cargo xtask atlas` rasterizes these files at 2x into the `sift-widgets` atlas (`crates/sift-widgets/src/atlas/`) and `cargo xtask atlas --check` fails when the committed atlas is stale. Each SVG paints two inks: elements with class `hi` are the highlight ink and elements with class `lo` the base ink; every painted element carries one of the two. The shader tints both from theme tokens, so one sprite serves both games.

| File | Sprite | Wrap |
| --- | --- | --- |
| `corner.svg` | Filigree corner, drawn for the top-left and mirrored for the others | Clamp |
| `separator.svg` | Centre ornament of a separator | Clamp |
| `edge-poe1.svg`, `edge-poe2.svg` | One period of the double rule and dot chain, per game | Repeat along the edge |
| `solid.svg` | Solid texel for hairline rules | Clamp |
