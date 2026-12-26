import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { namesOf } from "../src/features/settings/tokens/profile-name";

/**
 * The rule that `ztl` has for the name of a profile, read from its code: how long a name may be,
 * and which characters it takes besides letters and digits. A name that breaks it stops
 * `ztl login --profile` with "the name of a profile has up to 64 letters, digits, - and _".
 */
function ruleOfZtl(): RegExp {
  const source = readFileSync(new URL("../../crates/cli/src/profile.rs", import.meta.url), "utf8");
  const [, parse = ""] = /impl ProfileName \{(.*?)\n\}/s.exec(source) ?? [];
  const [, longest = ""] = /\(1\.\.=(\d+)\)\.contains\(&name\.len\(\)\)/.exec(parse) ?? [];
  const [, others = ""] = /is_ascii_alphanumeric\(\) \|\| matches!\(b, ([^)]*)\)/.exec(parse) ?? [];
  const more = [...others.matchAll(/b'(.)'/g)].map(([, character = ""]) => `\\${character}`);
  expect(Number(longest), "the longest name of a profile, in profile.rs").toBeGreaterThan(0);
  expect(more.length, "the characters of a profile's name, in profile.rs").toBeGreaterThan(0);
  return new RegExp(`^[A-Za-z0-9${more.join("")}]{1,${longest}}$`);
}

it("connects every token under a profile name that ztl takes", () => {
  const rule = ruleOfZtl();
  expect("home").toMatch(rule);
  expect("no spaces").not.toMatch(rule);
  const names = [
    "Claude Code on the laptop",
    "x".repeat(100),
    "Küche für Jörg",
    "日本語",
    "; rm -rf ~",
    "--replace",
    "",
  ];
  for (const name of names) {
    for (const last_four of ["a1b2", "A_-9", "!!!!", ""]) {
      expect(namesOf({ name, last_four }).profile).toMatch(rule);
    }
  }
});
