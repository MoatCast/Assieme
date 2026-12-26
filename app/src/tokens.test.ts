import { expect, test } from "vitest";
import css from "./tokens.css?raw";

const files = import.meta.glob<string>("./**/*.{css,ts,tsx}", { query: "?raw", import: "default", eager: true });

// Paper file "Assieme", look A: get_tokens on 24 Dec 2026, token hash 4f698b7c; the evening colours on 26 Dec. Update both sides when Paper changes.
const PAPER: Record<string, string> = {
  "--color-ground": "#17130F", "--color-surface": "#211B16", "--color-raised": "#2D251E", "--color-border": "#3A3027",
  "--color-border-strong": "#4E4136", "--color-text": "#F1E7D6", "--color-text-soft": "#BFB2A0", "--color-text-mute": "#A39582",
  "--color-needs-you": "#E8735A", "--color-needs-you-text": "#F29A85", "--color-needs-you-tint": "#3A211A",
  "--color-needs-you-border": "#6E3A2C", "--color-assieme": "#9DB8E0", "--color-assieme-tint": "#1F2630",
  "--color-assieme-border": "#3A4A60", "--color-working": "#8CC79A", "--color-note-text": "#E3CFA0", "--color-note-tint": "#2A2418",
  "--color-note-border": "#5A4A26", "--color-key": "#F1E7D6", "--color-key-text": "#17130F", "--color-key-edge": "#A8987F",
  "--color-key-secondary": "#4A3A30", "--color-key-secondary-edge": "#1E1612", "--color-focus": "var(--color-text)",
  "--color-terminal": "#12100E", "--color-terminal-text": "#E6DDCD", "--color-terminal-dim": "#958A7C",
  "--color-diff-add": "#1A2B21", "--color-diff-add-text": "#8FD3A8", "--color-diff-del": "#33201C",
  "--color-diff-del-text": "#F2A593", "--color-scrim": "#0B0907CC", "--color-control-edge": "#806F5E",
  "--color-key-hover": "#FFF8EC", "--color-key-secondary-hover": "#5A4739",
  "--color-evening-mac-ground": "#461918", "--color-evening-mac-surface": "#291010", "--color-evening-mac-raised": "#381717",
  "--color-evening-mac-border": "#512A28", "--color-evening-mac-border-strong": "#704442", "--color-evening-mac-control-edge": "#8D6B62",
  "--color-evening-mac-key-secondary": "#593230", "--color-evening-mac-key-secondary-hover": "#6A3E3B", "--color-evening-mac-key-secondary-edge": "#1B0909",
  "--color-evening-task-ground": "#421C14", "--color-evening-task-surface": "#28120E", "--color-evening-task-raised": "#351A15",
  "--color-evening-task-border": "#4E2D25", "--color-evening-task-border-strong": "#6D473F", "--color-evening-task-control-edge": "#896D60",
  "--color-evening-task-key-secondary": "#55352D", "--color-evening-task-key-secondary-hover": "#664138", "--color-evening-task-key-secondary-edge": "#1A0A07",
  "--color-evening-team-ground": "#3D2114", "--color-evening-team-surface": "#25140E", "--color-evening-team-raised": "#321C14",
  "--color-evening-team-border": "#493025", "--color-evening-team-border-strong": "#674A3F", "--color-evening-team-control-edge": "#846F61",
  "--color-evening-team-key-secondary": "#51382E", "--color-evening-team-key-secondary-hover": "#614438", "--color-evening-team-key-secondary-edge": "#170B07",
  "--color-evening-needs-you-tint": "#6A2420", "--color-evening-needs-you-border": "#A04A3C", "--color-evening-note-tint": "#4F3512",
  "--color-evening-note-border": "#8A6A2C",
  "--font-ui": '"Instrument Sans"', "--font-code": '"IBM Plex Mono"',
  "--text-xs": "12px", "--text-sm": "14px", "--text-lg": "18px", "--text-xl": "22px", "--text-display": "34px",
  "--leading-xs": "16px", "--leading-body": "20px", "--leading-lg": "24px", "--leading-heading": "28px", "--leading-code": "18px",
  "--leading-display": "38px",
  "--spacing-0_5": "2px", "--spacing-1": "4px", "--spacing-1_5": "6px", "--spacing-2": "8px", "--spacing-2_5": "10px",
  "--spacing-3": "12px", "--spacing-4": "16px", "--spacing-5": "20px",
  "--spacing-6": "24px", "--spacing-7": "28px", "--spacing-8": "32px", "--spacing-10": "40px",
  "--size-hit": "24px", "--size-bar": "52px", "--size-sheet": "440px", "--size-side-panel": "460px",
  "--size-sheet-md": "560px", "--size-sheet-lg": "720px",
  "--radius-xs": "4px", "--radius-sm": "6px", "--radius-row": "8px", "--radius-key": "8px",
  "--radius-md": "10px", "--radius-window": "12px", "--radius-card": "12px", "--radius-panel": "14px",
};

const declared = (name: string) => css.match(new RegExp(`^\\s*${name}:\\s*([^;]+);`, "m"))?.[1].trim();
const names = (text: string) => [...text.matchAll(/^\s*(--[\w-]+):/gm)].map((m) => m[1]);

test("every Paper token exists with Paper's value", () => {
  for (const [name, value] of Object.entries(PAPER)) {
    const got = declared(name);
    expect(got, name).toBeDefined();
    // Fonts carry a local fallback after Paper's family.
    expect(name.startsWith("--font-") ? got!.split(",")[0] : got, name).toBe(value);
  }
});

test("each setup step has the full set of evening colours, in place of the brown ones, and only .evening uses them", () => {
  const evening = Object.keys(PAPER).filter((n) => n.startsWith("--color-evening-"));
  const of = (step: string) => evening.filter((n) => n.startsWith(`--color-evening-${step}-`));
  const shared = evening.filter((n) => !/-evening-(mac|task|team)-/.test(n));
  const plain = (n: string) => n.replace(/evening-((mac|task|team)-)?/, "");
  const puts = (selector: string) => css.split(`\n${selector} {`)[1].split("}")[0].match(/--color-[\w-]+: [^;]+/g);
  const wanted = (list: string[]) => list.map((n) => `${plain(n)}: var(${n})`);
  expect(puts(".evening")).toEqual(wanted([...of("mac"), ...shared]));
  for (const step of ["task", "team"]) {
    expect(of(step).map(plain)).toEqual(of("mac").map(plain));
    expect(puts(`.evening:is([data-colours="${step}"], :has([data-colours="${step}"]))`)).toEqual(wanted(of(step)));
  }
  for (const n of evening) expect(plain(n) in PAPER, n).toBe(true);
  expect(Object.keys(files).filter((f) => !/tokens\.(css|test\.ts)/.test(f) && /var\(--color-evening-/.test(files[f]))).toEqual([]);
});

test("every other token is a terminal colour", () => {
  expect(names(css).filter((n) => !(n in PAPER) && !n.startsWith("--color-ansi-"))).toEqual([]);
});

test("no file uses a token that tokens.css doesn't declare", () => {
  const used = Object.keys(files).filter((f) => f !== "./tokens.test.ts")
    .flatMap((f) => [...files[f].matchAll(/var\((--(?:color|text|leading|spacing|size|radius|font|shadow|key)-[\w-]+)/g)].map((m) => `${f}: ${m[1]}`));
  expect(used.length).toBeGreaterThan(100);
  expect(used.filter((u) => !declared(u.split(": ")[1]))).toEqual([]);
});

test("no_file_uses_a_dropped_token", () => {
  const css = Object.keys(files).filter((f) => f.endsWith(".css"));
  expect(css.length).toBeGreaterThan(20);
  expect(css.filter((f) => /--spacing-3_5|--spacing-4_5|--radius-key-sm/.test(files[f]))).toEqual([]);
});

test("no .btn- class: keys and text actions come from ui/Key", () => {
  expect(Object.keys(files).filter((f) => f !== "./tokens.test.ts" && /(?<![\w-])btn-(primary|secondary|quiet)\b/.test(files[f]))).toEqual([]);
});

// A mark typed as text: any tick or ring, or a × or ! standing alone. Comments, "40 × 52" and sentences are fine.
const TYPED_MARK = /[✓✔✕✗✘◌○]|>\s*[×!]\s*<|(["'`])[×!]\1/;
const withoutComments = (code: string) => code.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|\s)\/\/.*$/gm, "$1");

test("no typed marks: StatusMark and IconButton draw them", () => {
  for (const bad of ["<b>✓ Sent</b>", "<button>×</button>", 'ok ? "" : "!"']) expect(TYPED_MARK.test(bad), bad).toBe(true);
  for (const fine of ["<p>40 × 52 px</p>", "if (!open) return;", "<p>Done!</p>"]) expect(TYPED_MARK.test(fine), fine).toBe(false);
  // Musician.tsx draws its own bubble.
  const screens = Object.keys(files).filter((f) => /\.tsx?$/.test(f) && !/\.test\.|\/test\/|Musician\.tsx/.test(f));
  expect(screens.filter((f) => TYPED_MARK.test(withoutComments(files[f])))).toEqual([]);
});

test("dark only: no light/dark switch", () => {
  expect(css).not.toMatch(/prefers-color-scheme|var\(--light|var\(--dark|light-dark\(/);
});

test("no --quiet-* names are left", () => {
  expect(css).not.toMatch(/--quiet-/);
});

test("every var() in tokens.css names a declared property", () => {
  for (const [, target] of css.matchAll(/var\((--[\w-]+)\)/g)) expect(declared(target), target).toBeDefined();
});

// Hex, colour functions, and named colours given to a colour property or attribute.
const COLOUR = new RegExp([
  String.raw`#[0-9a-fA-F]{3,8}\b(?![\w-])`,
  String.raw`\b(rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(`,
  String.raw`\b(fill|stroke|color|background(-color)?|border(-\w+)?(-color)?|outline(-color)?|stop-color)\s*[:=]\s*['"]?(white|black|red|green|blue|gray|grey|orange|yellow|purple|pink|silver|navy|maroon|teal)\b`,
  String.raw`\b(fill|stroke)=\\?['"](white|black|red|green|blue|gray|grey)\b`,
].join("|"));

test("the colour check catches each form", () => {
  for (const bad of ["color: #fff;", "fill: rgb(1,2,3)", "c: oklch(0.5 0.1 20)", "c: lab(50 2 3)", "c: color(display-p3 1 0 0)",
    "stroke='white'", 'fill="black"', "background: red;"]) expect(COLOUR.test(bad), bad).toBe(true);
  for (const fine of ["color: var(--color-text);", "color-mix(in srgb, var(--color-key-text) 60%, transparent)", "stroke='currentColor'",
    "#root", "white-space: nowrap"]) expect(COLOUR.test(fine), fine).toBe(false);
});

const sources = () => Object.keys(files).filter((f) => !/tokens\.css|tokens\.test\.ts/.test(f));

test("no colour outside tokens.css, tests included", () => {
  expect(sources().filter((f) => COLOUR.test(files[f]))).toEqual([]);
});

test("no --quiet-* name anywhere in src", () => {
  expect(sources().filter((f) => /--quiet-/.test(files[f]))).toEqual([]);
});
