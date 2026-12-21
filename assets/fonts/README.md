# Sift fonts

Unmodified OFL fonts for the Reliquary design ([ADR 0011](../../docs/adr/0011-design-system.md)). `sift-widgets` embeds them with `include_bytes!` and registers them with iced. Each family keeps its `OFL.txt` next to the files. Fontin is never used.

| Files | Family | Source |
| --- | --- | --- |
| `marcellus-sc/MarcellusSC-Regular.ttf` | Marcellus SC 400 (Reserved Font Name "Marcellus") | [google/fonts `ofl/marcellussc`](https://github.com/google/fonts/tree/b0b224f8ce4347634f9bb15171a182c280efef78/ofl/marcellussc) at `b0b224f` |
| `eb-garamond/EBGaramond-{Regular,Medium,SemiBold,Italic}.otf` | EB Garamond 400, 500, 600 and 400 italic | [octaviopardo/EBGaramond12 `fonts/otf`](https://github.com/octaviopardo/EBGaramond12/tree/106a4a6d377987459ae5e68673a4570f13b957fb/fonts/otf) at `106a4a6` |

EB Garamond ships as static OTF instances rather than the Google Fonts variable file so each token weight maps to an exact face. Add a face here only when a token needs it.
