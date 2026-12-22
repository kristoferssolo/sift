# Tabbed layout

[`index.html`](index.html) is the approved mock for Sift's layout and colours (D7, variant "A · Close"). It replaces the List mock ([ADR 0011](../../../adr/0011-design-system.md)). Open it in a browser; it is one self-contained file with no network requests apart from the Open in Trade links.

## What it shows

One compact window, at most 560 px wide, with the Sift logo, a game selector, a tab bar and a close button (Esc):

- **Price check:** the item with its filter verdict and price estimate; chips for links or sockets, quality, item level and base type; the item's mods inline with checkboxes and editable min and max bounds; Search and Open in Trade; and scrolling listings that expand to the full item, each with a Whisper or Hideout button.
- **Filter editor:** the matching rule's tier, Show or Hide, conditions and base types, a label preview with font size and colours, and effects.
- **Economy audit, Regex, History and Settings:** tabs only; their content reads "Not mocked yet". They are mocked separately in [`tabs/`](../tabs/README.md).

The game selector switches between a PoE1 and a PoE2 body armour. The window narrows to phone width.

Items, sellers, prices and filter rules are invented or taken from the item parser fixtures. Search filters the page's own listings, Whisper, Hideout and Save only simulate, and Open in Trade opens Standard without the mock's filters.

## Sources

- The logo is Sift's own [`sift.svg`](../../../../assets/icons/sift.svg). The other icons and the armour drawings are original inline SVG. The page has no Grinding Gear Games art or fonts and nothing from Scalpel's code, styles, assets or text.
- [Source Sans 3](https://github.com/adobe-fonts/source-sans) 3.052R Regular and Bold are embedded as WOFF data under the SIL Open Font License 1.1, with Reserved Font Name "Source". The copyright line and licence text sit next to the `@font-face` rules.

## Tokens

The page opens with a snapshot of the `tokens.css` it was drawn on. The `.close` rules override that snapshot, and [`tokens.toml`](../../../../crates/sift-theme/tokens.toml) holds the resulting values. The generated [`tokens.css`](../../tokens.css) is the current source for new mocks.
