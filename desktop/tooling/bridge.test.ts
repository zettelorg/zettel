/**
 * The bridge is written down twice: here, where the app makes it, and in `web/`, where a page uses it. The
 * two are separate packages and share no code, so this compares the two declarations.
 */
import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { MEMBERS } from "../src/shared/bridge.ts";

/** The members of `ZettelDesktop` as a file declares them, without comments and the names of what they take. */
function declared(path: string): string[] {
  // A checkout on Windows may end its lines with two characters.
  const source = readFileSync(new URL(path, import.meta.url), "utf8").replaceAll("\r\n", "\n");
  const inside = /export interface ZettelDesktop \{\n(?<members>[\s\S]*?)\n\}/.exec(source)
    ?.groups?.["members"];
  if (inside === undefined) throw new Error(`${path} declares no ZettelDesktop`);
  return inside
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "" && !line.startsWith("/"))
    .map((line) => line.replace(/^(?<member>\w+)\(\w+: /, "$<member>(given: "));
}

const OURS = "../src/shared/bridge.ts";
const OF_THE_PAGE = "../../web/src/lib/desktop.ts";

describe("the bridge, as the app and the web app declare it", () => {
  it("is the same four members with the same types", () => {
    expect(declared(OURS)).toEqual([
      "readonly version: string;",
      "notify(given: { title: string; body: string; tag: string; path: string }): void;",
      "setUnread(given: number): void;",
      "openExternal(given: string): void;",
    ]);
    expect(declared(OF_THE_PAGE)).toEqual(declared(OURS));
  });

  it("has the members that the app compares a page with", () => {
    const names = declared(OURS).map(
      (line) => /^(?:readonly )?(?<name>\w+)/.exec(line)?.groups?.["name"],
    );
    expect(names).toEqual([...MEMBERS]);
  });
});
