import { expect, test } from "vitest";

// @ts-expect-error type error without @types/node package, as in vite.config.ts
const fs = (await import("node:fs")) as { readFileSync: (f: string, e: string) => string; readdirSync: (d: string, o: object) => string[] };
const css = fs.readFileSync("src/tokens.css", "utf8");

// Paper file "Assieme", look A, from get_tokens on 28 Nov 2026. Update both sides when Paper changes.
const PAPER: Record<string, string> = {
  "--color-ground": "#17130F", "--color-surface": "#211B16", "--color-raised": "#2D251E", "--color-border": "#3A3027",
  "--color-border-strong": "#4E4136", "--color-text": "#F1E7D6", "--color-text-soft": "#BFB2A0", "--color-text-mute": "#A39582",
  "--color-needs-you": "#E8735A", "--color-needs-you-text": "#F29A85", "--color-needs-you-tint": "#3A211A",
  "--color-needs-you-border": "#6E3A2C", "--color-assieme": "#9DB8E0", "--color-assieme-tint": "#1F2630",
  "--color-assieme-border": "#3A4A60", "--color-working": "#8CC79A", "--color-working-tint": "#1C2A20",
  "--color-note-text": "#E3CFA0", "--color-note-tint": "#2A2418", "--color-note-border": "#5A4A26", "--color-key": "#F1E7D6",
  "--color-key-text": "#17130F", "--color-key-edge": "#A8987F", "--color-key-secondary": "#4A3A30",
  "--color-key-secondary-edge": "#1E1612", "--color-key-disabled": "#2D251E", "--color-focus": "var(--color-text)",
  "--color-terminal": "#12100E", "--color-terminal-text": "#E6DDCD", "--color-terminal-dim": "#958A7C",
  "--color-diff-add": "#1A2B21", "--color-diff-add-text": "#8FD3A8", "--color-diff-del": "#33201C",
  "--color-diff-del-text": "#F2A593", "--color-scrim": "#0B0907CC", "--color-control-edge": "#806F5E",
  "--font-ui": '"Instrument Sans"', "--font-code": '"IBM Plex Mono"',
  "--text-xs": "12px", "--text-sm": "14px", "--text-md": "15px", "--text-lg": "18px", "--text-xl": "22px", "--text-display": "34px",
  "--spacing-0_5": "2px", "--spacing-1": "4px", "--spacing-1_5": "6px", "--spacing-2": "8px", "--spacing-2_5": "10px",
  "--spacing-3": "12px", "--spacing-3_5": "14px", "--spacing-4": "16px", "--spacing-4_5": "18px", "--spacing-5": "20px",
  "--spacing-5_5": "22px", "--spacing-6": "24px", "--spacing-7": "28px", "--spacing-10": "40px",
  "--radius-xs": "4px", "--radius-sm": "6px", "--radius-key-sm": "7px", "--radius-row": "8px", "--radius-key": "8px",
  "--radius-md": "10px", "--radius-window": "12px", "--radius-card": "12px", "--radius-panel": "14px",
};

const declared = (name: string) => css.match(new RegExp(`^\\s*${name}:\\s*([^;]+);`, "m"))?.[1].trim();

test("every Paper token exists with Paper's value", () => {
  for (const [name, value] of Object.entries(PAPER)) {
    const got = declared(name);
    expect(got, name).toBeDefined();
    // Fonts carry a local fallback after Paper's family.
    expect(name.startsWith("--font-") ? got!.split(",")[0] : got, name).toBe(value);
  }
});

test("dark only: no light/dark switch", () => {
  expect(css).not.toMatch(/prefers-color-scheme|var\(--light|var\(--dark|light-dark\(/);
});

// Old names with no look A token yet (Paper --quiet-dark-waste and --quiet-dark-waste-text), until Wave 2.
const LEGACY_VALUES: Record<string, string> = { "--quiet-waste": "#D9A441", "--quiet-waste-text": "#E0B45E" };

test("every --quiet-* alias points at a declared token", () => {
  const aliases = [...css.matchAll(/^\s*(--quiet-[\w-]+):\s*([^;]+);/gm)];
  expect(aliases.length).toBeGreaterThan(60);
  for (const [, name, value] of aliases) {
    if (name in LEGACY_VALUES) {
      expect(value, name).toBe(LEGACY_VALUES[name]);
      continue;
    }
    expect(value, name).toMatch(/^(var\(--[\w-]+\)|none)$/);
    if (value !== "none") expect(declared(value.slice(4, -1)), `${name} -> ${value}`).toBeDefined();
  }
});

test("every var() in tokens.css names a declared property", () => {
  for (const [, target] of css.matchAll(/var\((--[\w-]+)\)/g)) expect(declared(target), target).toBeDefined();
});

// Wave 2 moves these into tokens; no new file may join the list.
const STILL_TO_MOVE = new Set(["AgentPanel.css", "FixRow.css", "Terminal.tsx"]);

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

test("no colour outside tokens.css", () => {
  const offenders = fs.readdirSync("src", { recursive: true })
    .filter((f) => /\.(css|tsx?)$/.test(f) && !/\.test\.|tokens\.css|musicians\.gen/.test(f) && !STILL_TO_MOVE.has(f))
    .filter((f) => COLOUR.test(fs.readFileSync(`src/${f}`, "utf8")));
  expect(offenders).toEqual([]);
});
