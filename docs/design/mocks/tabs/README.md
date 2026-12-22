# Tab mocks

Approved mocks for the tabs that the [tabbed layout](../tabbed/README.md) left open (D8). Each page is one self-contained file that opens on its own tab. The game selector switches between PoE1 and PoE2; with scripts disabled, the page shows its PoE1 state.

| Page | What it shows |
| --- | --- |
| [`audit/`](audit/index.html) | Economy audit: suggested tier changes for the open filter, grouped by direction. "Raise tier" starts ticked and "Lower tier" unticked, because lowering can hide items. The count and Apply button follow the selection |
| [`regex/`](regex/index.html) | Regex: Want and Avoid checkboxes per mod, a search string with its character limit, and presets. Want uses the Show colour and Avoid the Hide colour, always with their labels |
| [`history/`](history/index.html) | History: recent price checks with a search field. Selecting one reopens it in the price check tab |
| [`settings/`](settings/index.html) | Settings per profile: league and trade, loot filter, hotkeys and overlay size. Changes save immediately. The overlay is placed by dragging it, so there are no position fields |

The four pages share their styles and script, so any tab can be opened from any page.

Prices, checks, profiles and tier changes are simulated, and the regex terms are placeholders that have not been tested in game. Nothing is saved, and the pages make no network requests apart from the Open in Trade links. The drawings are original inline SVG, and the logo and embedded Source Sans 3 (SIL Open Font License 1.1, text beside the `@font-face` rules) are the same as in the tabbed mock. The pages have no Grinding Gear Games art or fonts and nothing from Scalpel or poe.re.
