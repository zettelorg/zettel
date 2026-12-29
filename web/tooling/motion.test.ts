import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

const base = readFileSync(new URL("../src/ui/styles/base.css", import.meta.url), "utf8");

/** What the stylesheet says of everything on a page where somebody asks for less motion. */
function ofEverything(): Map<string, string> {
  const rule =
    /@media \(prefers-reduced-motion: reduce\) \{\s*\*,\s*\*::before,\s*\*::after \{([^}]*)\}/.exec(
      base,
    );
  const declarations = (rule?.[1] ?? "").split(";").map((declaration): [string, string] => {
    const [name = "", value = ""] = declaration.trim().split(/:\s*/);
    return [name, value];
  });
  return new Map(declarations);
}

// With any time, however short, a transition keeps the old value of whatever changes until the next
// frame, and what is measured in between is where it was. `e2e/smoke.spec.ts` sees that in a browser.
it("gives a transition no time at all where somebody asks for less motion", () => {
  expect(ofEverything().get("transition-duration")).toBe("0s !important");
});
