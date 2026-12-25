import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

/**
 * The theme is applied twice: by a script in index.html before the first paint, and by
 * src/ui/theme.ts afterwards. They agree only while they read the same storage key and write the
 * same attribute.
 */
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
