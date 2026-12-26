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
| `--color-surface` | The panel beside the list, one step up | Main panel, cards inside a sheet, segmented control and chip background |
| `--color-raised` | Something laid over the window | Menus, sheets, side panels, a selected list row; the chosen segment or chip (with a 1 px `--color-text-mute` edge); hover behind text actions, icon buttons and outline keys |
| `--color-border` | Quiet separation | Dividers, header and footer rules, card edges |
| `--color-border-strong` | A visible edge | Menu, sheet and panel outlines; spinner track; the highlighted menu row's fill; an inline dropdown's underline |
| `--color-text` | Ivory ink, the main text | Names, titles, body text that must be read |
| `--color-text-soft` | Secondary text | Descriptions, what an agent is doing, bar actions |
| `--color-text-mute` | Least important text, still 4.5:1 on ground | Times, counts, group labels, menu headings, "Coming soon" |
| `--color-needs-you` | The one signal colour | Only what needs the person: the "!" and the square on a question card. Never decoration |
| `--color-needs-you-text` | Coral that reads as text | Needs-you labels, the row's second line and time, "1 needs you" |
| `--color-needs-you-tint`, `-border` | The needs-you row and question card | Only behind and around needs-you content |
| `--color-assieme` | Stage blue: Assieme's own voice | The A badge, Assieme's lines, the checking spinner's arc. Nothing else is blue |
| `--color-assieme-tint`, `-border` | A block Assieme speaks in | Assieme's cards and the tile it is fixing |
| `--color-working` | Done and working | ✓ in results and check rows, "Connected" |
| `--color-note-text`, `-tint`, `-border` | A warning that is not the person's to answer | Notes such as "your phone reaches this Mac only while it is awake", limits close to the end |
| `--color-key`, `--color-key-text`, `--color-key-edge` | Ivory key: the deliberate action | Only the primary action of a place (one per sheet or card), an answer the agent recommended, a checked checkbox. Chosen options (segments, chips, menu grid choices) never use ivory |
| `--color-key-hover`, `--color-key-secondary-hover` | A key under the pointer | The ivory and the brown key's hover fill only |
| `--color-key-secondary`, `-edge` | Brown key | Other actions beside a primary; small bar keys such as "+ Add agent" |
| `--color-focus` | The keyboard ring | 2 px ring with a 2 px gap on every focusable element |
| `--color-terminal`, `-text`, `-dim` | Terminals stay dark and neutral | Terminal frames and their header |
| `--color-ansi-*` | The terminal's own 16-colour palette, as the tools print it; not part of the look | Read by `Terminal.tsx` for xterm only; never used on screen chrome |
| `--color-diff-add`, `-text`, `--color-diff-del`, `-text` | Changed lines in a review | Diffs only |
| `--color-scrim` | Dims the window behind a sheet, and menu and sheet shadows | Behind sheets and side panels |
| `--color-control-edge` | The edge of a field or a two-way control (3:1) | Text fields, dropdowns, segmented controls, an off switch, an empty checkbox, the highlighted menu row's edge |

### Setup in the evening

The setup pages, Welcome to Start, stand on the painted stage after sunset, so their ground and cards take its colour. It turns
from red to brown on the way to the main window: `--color-evening-mac-*` for This Mac (with installing and signing in),
`--color-evening-task-*` for Task and Bring your team over, `--color-evening-team-*` for Team, Choose a different team and
Team rules. Each step has the same nine colours; four note colours (`--color-evening-needs-you-*`, `-note-*`) serve them all.

A page says which step it is on (`step` on SetupPage). The class `.evening` on the pages' wrapper puts that step's set in
place of the colours of the same name, so no component knows about it and no screen names an evening colour. The colours
blend for 2.4 s from one step to the next, and the scenery with them (`--tone`, Setup.css); with Reduce Motion, or the
musicians still, they change at once. Text, ivory keys, status marks and focus rings stay the same. "Getting Assieme ready"
and the main window stay brown.

Four parts take another evening colour than their name says (Setup.css, "Evening"): menus, sheets and side panels are
`surface`; dropdowns and text fields are `surface` inside; a menu's highlighted row is `key-secondary`; text actions, bar
actions and icon buttons hover with `key-secondary`.

## Type

| Token | Why | Where |
|---|---|---|
| `--font-ui` (Instrument Sans) | Calm, slightly theatrical sans | All interface text |
| `--font-code` (IBM Plex Mono) | Things the person typed or the machine names | Agent names, team and branch names, paths, terminal text, answer numbers |
| `--text-xs` 12 | Labels and small print | Group labels, menu headings, terminal header |
| `--text-sm` 14 | Default | Rows, menus, body text, keys, text actions, menu notes, field messages |
| `--text-lg` 18 | Titles | Sheet and panel titles |
| `--text-xl` 22 | The question an agent asks | Question cards, verdict lines |
| `--text-display` 34 | The first words a new person reads | The Welcome title only |

Line heights are `--leading-*`: `xs` 16 for 12 px text, `body` 20 for 14 px text, `lg` 24 for 18 px titles, `heading` 28
for 22 px, `display` 38 for the 34 px title, and `code` 18 for terminal lines only. Use the one the frame shows, never a
new number. Titles have no letter-spacing.
Weights: 400 for text, 500 for agent names and titles, 600 for keys and labels, 700 only in the A badge.

## Space, size and shape

- `--spacing-*` follow Paper's scale from 2 to 40 px (`0_5` = 2 px … `8` = 32 px, `10` = 40 px). Use them for every
  gap and padding.
- Fixed sizes: `--size-bar` 52 (top bar), `--size-hit` 24 (smallest hit area: icon buttons, the switch, the checkbox),
  `--size-side-panel` 460, and the three sheet widths `--size-sheet` 440 (sm: a question with keys; also notices),
  `--size-sheet-md` 560 (a form) and `--size-sheet-lg` 720 (a list or a preview).
- Radii: `--radius-xs` 4 (A badge, checkbox, small segments), `--radius-sm` 6 (small keys, segments, chips, icon
  buttons), `--radius-row` 8 (rows, menu items, fields, text
  actions), `--radius-key` 8 (keys), `--radius-md` 10 (terminal), `--radius-card` 12 (cards, menus, notices),
  `--radius-panel` 14 (the panel, sheets, side panels). `--radius-window` 12 is the window frame.
- Sizes Paper writes as plain numbers inside its components stay plain numbers in `app/src/ui/` (menu widths 312 and
  360, row heights 36, the 14 px mark, the 36 × 20 switch). Screens never type them: they use the pieces.
- `tokens.css` holds Paper's tokens and the terminal's `--color-ansi-*` colours only; `tokens.test.ts` fails on any other
  token, on a `.btn-` class and on a typed mark (✓, ◌, ×, ○, !) used in place of StatusMark or IconButton.

## Keys

A key is a raised block with a hard lower edge (3 px on md, 2 px on sm and xs, 1 px when pressed, the label moving
down by the edge it loses), never a gradient or glow. Sizes: md 36 (14/20, padding 8/16, `--radius-key`), sm 28 and xs
24 (both `--radius-sm`; xs is 12 px). Hover lightens the fill (`--color-key-hover`, `--color-key-secondary-hover`; the
outline key takes `--color-raised`). Disabled keeps its fill, drops its edge and goes to half opacity, the rule every
control follows. One ivory key per place; the rest are brown. Text actions are underlined text, not keys. Shared
pieces live in `app/src/ui/`; use them instead of new CSS.

## Cards, notes and navigation

- `QuestionCard` is the one card for a question or a message with actions: `needs` coral, `note` yellow, `assieme` blue,
  `neutral` raised with a green label and no square.
- `InlineNote` stays inside a page or sheet until its cause is gone; a message that leaves by itself is a `Notice`.
- `Breadcrumb` goes back one level, `PanelHeader` names a panel, `Radio` is one choice out of several (a chosen one has the
  thick ivory ring). Put a question's radios in a `radiogroup` with a `name` of their own.
