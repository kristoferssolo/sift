# Sift fonts

Unmodified OFL fonts for the List design ([ADR 0011](../../docs/adr/0011-design-system.md)). `sift-widgets` embeds them with `include_bytes!` and registers them with iced. Each family keeps its licence as `OFL.txt` next to the files. Fontin is never used.

| Files | Family | Source |
| --- | --- | --- |
| `source-sans-3/SourceSans3-{Regular,Bold}.otf` | Source Sans 3 400 and 700 (Reserved Font Name "Source") | `OTF-source-sans-3.052R.zip` from the [adobe-fonts/source-sans 3.052R release](https://github.com/adobe-fonts/source-sans/releases/tag/3.052R) (commit `ed18089`) |

`OFL.txt` is `LICENSE.md` from the same tag. Pinned SHA-256 checksums:

| File | SHA-256 |
| --- | --- |
| `OTF-source-sans-3.052R.zip` | `a4ebbdea20b08ccbd7bf3665a9462454eefdd01d9a6307129d3b3d4672981074` |
| `SourceSans3-Regular.otf` | `08df266400933d3178d081a45f94a08814c3e55b4b7dd2e0ff69cb1329f13ab6` |
| `SourceSans3-Bold.otf` | `7776ddb9f3eb58683e59f28d558d8896b768c2d0c80799fb3f1c56c54dfd98c9` |

The static OTF instances are used rather than the variable font so each token weight maps to an exact face. The tabbed mock uses only Regular and Bold; add a face here only when a token needs it.
