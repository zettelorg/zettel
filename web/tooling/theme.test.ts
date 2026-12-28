import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const html = read("../index.html");
const script = read("../public/theme.js");
const store = read("../src/ui/theme.ts");
const key = /THEME_STORAGE_KEY = "([^"]+)"/.exec(store)?.[1] ?? "";

/** What the script made of a page: its theme, and the colour of the system's bar above it. */
interface Started {
  theme: unknown;
  bar: string;
}

/** Runs the script in a browser with this system theme and storage. */
function start(system: "light" | "dark", saved: string | null | Error): Started {
  const dataset: Record<string, unknown> = {};
  const bar = { content: /<meta name="theme-color" content="([^"]+)"/.exec(html)?.[1] ?? "" };
  runInNewContext(script, {
    document: {
      documentElement: { dataset },
      querySelector: (selector: string) =>
        selector === 'meta[name="theme-color"]'
          ? {
              setAttribute(name: string, value: string) {
                if (name === "content") bar.content = value;
              },
            }
          : null,
    },
    matchMedia: (query: string) => ({ matches: query === `(prefers-color-scheme: ${system})` }),
    localStorage: {
      getItem(name: string) {
        if (saved instanceof Error) throw saved;
        return name === key ? saved : null;
      },
    },
  });
  return { theme: dataset["theme"], bar: bar.content };
}

const themeOf = (system: "light" | "dark", saved: string | null | Error) =>
  start(system, saved).theme;

/**
 * The theme is applied twice: by public/theme.js before the first paint, and by src/ui/theme.ts
 * afterwards. They agree only while they read the same storage key and write the same attribute.
 */
describe("public/theme.js", () => {
  it("shares its key and attribute with the theme store and the tokens", () => {
    expect(key).not.toBe("");
    expect(store).toContain('dataset["theme"]');
    expect(read("../src/ui/styles/tokens.css")).toContain('[data-theme="dark"]');
  });

  it.each([
    ["light", null, "light"],
    ["dark", null, "dark"],
    ["light", "dark", "dark"],
    ["dark", "light", "light"],
    ["dark", "sepia", "dark"],
  ] as const)("on a %s system with %j saved, starts %s", (system, saved, theme) => {
    expect(themeOf(system, saved)).toBe(theme);
  });

  it.each(["light", "dark"] as const)("follows a %s system when storage is blocked", (system) => {
    expect(themeOf(system, new Error("The operation is insecure."))).toBe(system);
  });
});

/**
 * The system draws a bar above the page: the status bar of a phone, the title bar of the installed
 * app. It has the colour of the page, which is written down where no stylesheet reaches: in the
 * page before its styles are there, in the script that knows the theme first, in the store that
 * changes it later, and in the manifest, which has room for one theme only.
 */
describe("the colour of the system's bar", () => {
  const tokens = read("../src/ui/styles/tokens.css");
  const canvas = (theme: "light" | "dark") =>
    new RegExp(`\\[data-theme="${theme}"\\] \\{[^}]*?--canvas: (#[0-9a-f]{6});`).exec(tokens)?.[1];
  const manifest = read("../public/manifest.webmanifest");

  it("is the page's colour in each theme, as the script sets it before the first paint", () => {
    expect(canvas("light")).toMatch(/^#/);
    expect(canvas("dark")).toMatch(/^#/);
    expect(start("light", null).bar).toBe(canvas("light"));
    expect(start("dark", null).bar).toBe(canvas("dark"));
    expect(start("light", "dark").bar).toBe(canvas("dark"));
    expect(start("dark", "light").bar).toBe(canvas("light"));
  });

  it("is the light one in the page as it arrives, before the script that needs it there", () => {
    const tag = `<meta name="theme-color" content="${canvas("light") ?? ""}" />`;
    expect(html).toContain(tag);
    expect(html.indexOf(tag)).toBeLessThan(html.indexOf("/theme.js"));
  });

  it("is the same in the store that changes the theme later", () => {
    expect(store).toContain(`light: "${canvas("light") ?? ""}",`);
    expect(store).toContain(`dark: "${canvas("dark") ?? ""}",`);
  });

  it("is the light one in the manifest, for the bar and for the window before the page is there", () => {
    expect(manifest).toContain(`"theme_color": "${canvas("light") ?? ""}"`);
    expect(manifest).toContain(`"background_color": "${canvas("light") ?? ""}"`);
  });
});

describe("index.html", () => {
  const scripts = [...html.matchAll(/<script\b([^>]*)>([^]*?)<\/script>/g)];

  it("holds nothing a policy without inline scripts would block", () => {
    expect(scripts.length).toBeGreaterThan(0);
    for (const [, attributes, body] of scripts) {
      expect(attributes).toContain("src=");
      expect(body).toBe("");
    }
    expect(html).not.toMatch(/\son\w+=|javascript:/i);
  });

  it("runs the theme script in the head, and waits for it, so the first paint has its theme", () => {
    const [, attributes] = scripts[0] ?? [];
    // `async`, `defer` or `type="module"` would let the browser paint first.
    expect(attributes?.trim()).toBe('src="/theme.js"');
    expect(html.indexOf("/theme.js")).toBeLessThan(html.indexOf("</head>"));
  });
});

/**
 * The window width at which the layout changes is written in three places. CSS and JavaScript
 * agree only while all three use the same number in the same unit: with rem in one and px in
 * another, a reader with a larger font would get the drawer's button beside the sidebar column.
 */
describe("the narrow width", () => {
  const theme = read("../src/ui/styles/theme.css");
  const tokens = read("../src/ui/styles/tokens.css");
  const query = /NARROW_QUERY = "([^"]+)"/.exec(read("../src/lib/useMediaQuery.ts"))?.[1];
  const shell = /--breakpoint-shell: ([^;]+);/.exec(theme)?.[1];

  it("is in px in the Tailwind theme", () => {
    expect(shell).toMatch(/^\d+px$/);
    expect(theme.match(/--breakpoint-\w+: [^;]+;/g)).toEqual([
      "--breakpoint-shell: 760px;",
      "--breakpoint-wide: 1000px;",
    ]);
  });

  it("is the same in the media query that JavaScript reads", () => {
    expect(query).toBe(`(width < ${shell ?? ""})`);
  });

  it("is the same where the tokens change size", () => {
    expect(tokens).toContain(`@media (width < ${shell ?? ""}), (pointer: coarse)`);
    expect(tokens).toContain(`@media (width < ${shell ?? ""}) {`);
    expect(tokens).not.toMatch(/@media[^{]*\d(?:rem|em)\b/);
  });
});
