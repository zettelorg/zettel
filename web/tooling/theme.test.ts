import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

/**
 * The theme is applied twice: by a script in index.html before the first paint, and by
 * src/ui/theme.ts afterwards. They agree only while they read the same storage key and write the
 * same attribute.
 */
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

describe("the theme script in index.html", () => {
  const html = read("../index.html");
  const store = read("../src/ui/theme.ts");
  const key = /THEME_STORAGE_KEY = "([^"]+)"/.exec(store)?.[1];

  it("reads the key that the theme store writes", () => {
    expect(key).toBeDefined();
    expect(html).toContain(`localStorage.getItem("${key ?? ""}")`);
  });

  it("sets the attribute that the tokens select on", () => {
    expect(html).toContain("document.documentElement.dataset.theme");
    expect(store).toContain('dataset["theme"]');
    expect(read("../src/ui/styles/tokens.css")).toContain('[data-theme="dark"]');
  });

  it("runs before the app, so the first paint has the right theme", () => {
    expect(html.indexOf("<script>")).toBeGreaterThan(-1);
    expect(html.indexOf("<script>")).toBeLessThan(html.indexOf('<script type="module"'));
  });
});
