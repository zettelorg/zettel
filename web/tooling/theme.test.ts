import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const html = read("../index.html");
const script = read("../public/theme.js");
const store = read("../src/ui/theme.ts");
const key = /THEME_STORAGE_KEY = "([^"]+)"/.exec(store)?.[1] ?? "";

/** Runs the script in a browser with this system theme and storage, and returns the page's theme. */
function themeOf(system: "light" | "dark", saved: string | null | Error): unknown {
  const dataset: Record<string, unknown> = {};
  runInNewContext(script, {
    document: { documentElement: { dataset } },
    matchMedia: (query: string) => ({ matches: query === `(prefers-color-scheme: ${system})` }),
    localStorage: {
      getItem(name: string) {
        if (saved instanceof Error) throw saved;
        return name === key ? saved : null;
      },
    },
  });
  return dataset["theme"];
}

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
