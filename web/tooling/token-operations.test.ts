import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { CHANGING_ACCESS, deeds } from "../src/features/settings/tokens/operations";

const openapi: unknown = JSON.parse(
  readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8"),
);

/** The operations that an API token can change something with: they have a scope and an effect. */
function changesByTokens(): string[] {
  const found: string[] = [];
  JSON.stringify(openapi, (_key, value: unknown) => {
    if (typeof value !== "object" || value === null) return value;
    if (!("x-token" in value && "x-effect" in value && "operationId" in value)) return value;
    const { "x-token": scope, "x-effect": effect, operationId } = value;
    if (effect === "read") return value;
    if (scope !== "none" && typeof operationId === "string") found.push(operationId);
    return value;
  });
  return found.sort();
}

// "What a token did" says each change in words. A route that is new, or that tokens may use from
// now on, needs its words before a person reads its bare name there.
it("has words for every change that an API token can make", () => {
  const routes = changesByTokens();
  expect(routes.length).toBeGreaterThan(10);
  const twins = Object.keys(deeds).filter((name) => name.endsWith(CHANGING_ACCESS));
  for (const twin of twins) expect(routes).toContain(twin.slice(0, -CHANGING_ACCESS.length));
  const named = Object.keys(deeds).filter((name) => !twins.includes(name));
  expect(named.sort(), "bring `deeds` in tokens/operations.ts up to date").toEqual(routes);
});
