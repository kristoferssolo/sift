# Sift ornaments

Original SVG art for the Reliquary frame from the D1 mock ([#11](https://github.com/kristoferssolo/sift/pull/11)). The geometry is the mock's own; it contains no third-party or Grinding Gear Games material. The List direction replaced Reliquary as the default look ([ADR 0011](../../docs/adr/0011-design-system.md)); D6 removes these ornaments or keeps them optional.

`cargo xtask atlas` rasterizes these files at 2x into the `sift-widgets` atlas (`crates/sift-widgets/src/atlas/`) and `cargo xtask atlas --check` fails when the committed atlas is stale. Each SVG paints two inks: elements with class `hi` are the highlight ink and elements with class `lo` the base ink; every painted element carries one of the two. The shader tints both from theme tokens, so one sprite serves both games.

| File | Sprite | Wrap |
| --- | --- | --- |
| `corner.svg` | Filigree corner, drawn for the top-left and mirrored for the others | Clamp |
| `separator.svg` | Centre ornament of a separator | Clamp |
| `edge-poe1.svg`, `edge-poe2.svg` | One period of the double rule and dot chain, per game | Repeat along the edge |
| `solid.svg` | Solid texel for hairline rules | Clamp |
