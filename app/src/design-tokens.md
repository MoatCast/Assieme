# Design tokens (look A, "House lights down")

Every colour, font, size and radius in the app comes from `tokens.css`, which copies the Paper file "Assieme" (look A).
Paper leads: change a value there first, then here and in `tokens.test.ts`. No colour is typed anywhere else; the test
fails if one is. The app is dark only for now.

The look is a theatre with the house lights down: brown-black ground, warm charcoal panels, ivory ink, ivory keys.
Colour belongs to the musicians and to "needs you", not to the chrome. No gradients, glows, glass, tracked all-caps
labels, "→" inside buttons, or rows of identical rounded cards.

## Colour

| Token | Why it exists | Where it is allowed |
|---|---|---|
| `--color-ground` | The window itself, the darkest warm layer | Window background, top bar, list column; text on the A badge |
| `--color-surface` | The panel beside the list, one step up | Main panel, cards inside a sheet, a selected menu row, segmented control background |
| `--color-raised` | Something laid over the window | Menus, sheets, side panels, a selected list row |
| `--color-border` | Quiet separation | Dividers, header and footer rules, card edges |
| `--color-border-strong` | A visible edge | Menu, sheet and panel outlines; spinner track; window buttons in frames |
| `--color-text` | Ivory ink, the main text | Names, titles, body text that must be read |
| `--color-text-soft` | Secondary text | Descriptions, what an agent is doing, bar actions |
| `--color-text-mute` | Least important text, still 4.5:1 on ground | Times, counts, group labels, menu headings, "Coming soon" |
| `--color-needs-you` | The one signal colour | Only what needs the person: the "!" and the square on a question card. Never decoration |
| `--color-needs-you-text` | Coral that reads as text | Needs-you labels, the row's second line and time, "1 needs you" |
| `--color-needs-you-tint`, `-border` | The needs-you row and question card | Only behind and around needs-you content |
| `--color-assieme` | Stage blue: Assieme's own voice | The A badge, Assieme's lines, the checking spinner's arc. Nothing else is blue |
| `--color-assieme-tint`, `-border` | A block Assieme speaks in | Assieme's cards and the tile it is fixing |
| `--color-working` | Done and working | ✓ in results and check rows, "Connected" |
| `--color-working-tint` | Background of a success block | "Merged", the Fixed tag |
| `--color-note-text`, `-tint`, `-border` | A warning that is not the person's to answer | Notes such as "your phone reaches this Mac only while it is awake", limits close to the end |
| `--color-key`, `--color-key-text`, `--color-key-edge` | Ivory key: the deliberate action | Only the primary action of a place (one per sheet or card), answer 1, the selected segment |
| `--color-key-secondary`, `-edge` | Brown key | Other actions beside a primary; small bar keys such as "+ Add agent" |
| `--color-key-disabled` | A key that cannot be pressed now | Disabled keys only, with muted text |
| `--color-focus` | The keyboard ring | 2 px ring with a 2 px gap on every focusable element |
| `--color-terminal`, `-text`, `-dim` | Terminals stay dark and neutral | Terminal frames and their header |
| `--color-ansi-*` | The terminal's own 16-colour palette, as the tools print it; not part of the look | Read by `Terminal.tsx` for xterm only; never used on screen chrome |
| `--color-diff-add`, `-text`, `--color-diff-del`, `-text` | Changed lines in a review | Diffs only |
| `--color-scrim` | Dims the window behind a sheet, and menu and sheet shadows | Behind sheets and side panels |
| `--color-control-edge` | The edge of a field or a two-way control | Inputs, segmented controls, toggles |

## Type

| Token | Why | Where |
|---|---|---|
| `--font-ui` (Instrument Sans) | Calm, slightly theatrical sans | All interface text |
| `--font-code` (IBM Plex Mono) | Things the person typed or the machine names | Agent names, team and branch names, paths, terminal text, answer numbers |
| `--text-xs` 12 | Labels and small print | Group labels, menu headings, terminal header |
| `--text-sm` 14 | Default | Rows, menus, body text |
| `--text-md` 15 | Keys and the top bar's team name | Key labels, text actions |
| `--text-lg` 18 | Titles | Sheet and panel titles |
| `--text-xl` 22 | The question an agent asks | Question cards, verdict lines |
| `--text-display` 34 | Setup pages only | One heading per setup page |

Line heights are `--leading-*` (16, 17, 18, 19, 20, 21, 24, 28, 29, 30): use the one the frame shows, never a new number.
Weights: 400 for text, 500 for agent names and titles, 600 for keys and labels, 700 only in the A badge.

## Space, size and shape

- `--spacing-*` follow Paper's 2 px steps (`0_5` = 2 px … `10` = 40 px). Use them for every gap and padding.
- Fixed sizes from the frames: `--size-bar` 52 (top bar), `--size-row` 52 (list row, musician slot 40 × 52),
  `--size-list` 320, `--size-history` 260, `--size-menu` 312, `--size-row-menu` 232, `--size-submenu` 204, `--size-drop-line` 2 (the line where a dragged row lands), `--size-check` 14 (the ✓ column of menu items and check rows), `--size-hint` 160 (a menu hint's widest before it wraps), `--size-sheet` 440, `--size-side-panel` 460,
  `--size-hit` 24 (smallest hit area).
- Radii: `--radius-xs` 4 (A badge), `--radius-sm` 6 (segments), `--radius-key-sm` 7 (small keys, toggles),
  `--radius-row` 8 (rows, menu items), `--radius-key` 8 (keys), `--radius-md` 10 (terminal), `--radius-card` 12
  (cards, menus), `--radius-panel` 14 (the panel, sheets, side panels). `--radius-window` 12 is the window frame.

## Keys

A key is a raised block with a hard lower edge (`--key-edge` 3 px, `--key-edge-sm` 2 px on small keys), never a
gradient or glow. Pressed: the edge drops to 1 px and the label moves down. One ivory key per place; the rest are
brown. Text actions are underlined text, not keys. Shared pieces live in `app/src/ui/`; use them instead of new CSS.
