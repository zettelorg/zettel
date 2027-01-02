import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, it } from "vitest";

import { REFUSED } from "../src/test/refused-in-formulas.ts";
import { ATTRIBUTES, CLASS, STYLES, TAGS } from "../src/ui/shown/formula/allowed.ts";

const folder = join(import.meta.dirname, "../node_modules/temml/src");
/** The texts of the library's sources. Nothing of them is run for this. */
const sources = readdirSync(folder, { recursive: true, encoding: "utf8" })
  .filter((file) => file.endsWith(".js"))
  .map((file) => readFileSync(join(folder, file), "utf8"))
  .join("\n");

const found = (...patterns: RegExp[]): string[] => [
  ...new Set(patterns.flatMap((one) => [...sources.matchAll(one)].map(([, name = ""]) => name))),
];

const hyphenated = (name: string): string =>
  name.replaceAll(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);

it("knows every name that the sources of the library write, also where no formula above led", () => {
  const unknown = (kind: string, names: readonly string[], isKnown: (name: string) => boolean) => {
    // The library is read by how it is written: a search that finds nothing would hold nothing.
    expect(names.length).toBeGreaterThan(8);
    return names.filter((name) => !isKnown(name) && !(`${kind} ${name}` in REFUSED));
  };
  const tags = found(/MathNode\(\s*["'](\w+)["']/g, /MathNode\([^"'()]+\?\s*["'](\w+)["']/g);
  expect(unknown("tag", tags, (name) => TAGS.has(name))).toEqual([]);
  const attributes = found(/setAttribute\(\s*["']([\w-]+)["']/g).filter((name) => name !== "style");
  expect(unknown("attribute", attributes, (name) => ATTRIBUTES.has(name))).toEqual([]);
  const styles = found(
    /\.style\.(\w+)\s*=[^=]/g,
    /\.style\[["']([\w-]+)["']\]\s*=[^=]/g,
    /setAttribute\("style", ["']([\w-]+):/g,
  ).map(hyphenated);
  expect(unknown("style", styles, (name) => STYLES.has(name))).toEqual([]);
  const classes = found(
    /classes\.push\(\s*["']([\w-]*\w)["']/g,
    /["']((?:tml|wbk|chr|ff|temml)-[\w-]*[a-z\d])["']/g,
    /\[["']([a-z]+(?:-[a-z]+)*)["']\]\s*(?:,\s*\{|\))/g,
  );
  expect(unknown("class", classes, (name) => CLASS.test(name))).toEqual([]);
});
