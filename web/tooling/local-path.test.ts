import { expect, it } from "vitest";

import { compileErrors } from "./compile";

const prelude = `
  import { leaveFor } from "./lib/leave";
  import { LocalPath, safeNext } from "./lib/local-path";
  declare const text: string;
`;

it.each([
  ["a path that safeNext let through", `const next = safeNext(text); if (next) leaveFor(next);`],
  ["the fixed ones", `leaveFor("/"); leaveFor("/login?signed_out");`],
  ["the login page with a next", "leaveFor(`/login?next=${encodeURIComponent(text)}`);"],
])("leaveFor accepts %s", (_what, code) => {
  expect(compileErrors(prelude + code)).toEqual([]);
});

it.each([
  ["any text", `leaveFor(text);`, 2345],
  ["a next not checked for null", `leaveFor(safeNext(text));`, 2345],
  ["something that looks like one", `leaveFor({ href: text });`, 2345],
  ["one made by hand", `leaveFor(new LocalPath(text));`, 2673],
])("leaveFor refuses %s", (_what, code, error) => {
  expect(compileErrors(prelude + code)).toEqual([error]);
});
