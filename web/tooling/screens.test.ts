import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

const isObject = (value: unknown): value is object => typeof value === "object" && value !== null;

/**
 * The routes that the browser tests look at. The address of the file is in a variable, because the image
 * is built, and this file compiled with it, without the browser tests.
 */
async function testedRoutes(): Promise<Set<unknown>> {
  const file = new URL("../e2e/support/screens.ts", import.meta.url).href;
  const loaded: unknown = await import(/* @vite-ignore */ file);
  const all: unknown = isObject(loaded) && "screens" in loaded ? loaded.screens : [];
  const screens: unknown[] = Array.isArray(all) ? all : [];
  return new Set(screens.map((it) => (isObject(it) && "route" in it ? it.route : undefined)));
}

/** The path of every route that shows something, as `createRoute` has it, below those it is in. */
function shownRoutes(): string[] {
  const source = readFileSync(new URL("../src/app/routes.tsx", import.meta.url), "utf8");
  const routes = new Map<string, { parent: string; path: string; shows: boolean }>();
  for (const [, name = "", body = ""] of source.matchAll(
    /^const (\w+) = createRoute\(\{\n(.*?)^\}\);/gms,
  )) {
    routes.set(name, {
      parent: /getParentRoute: \(\) => (\w+)/.exec(body)?.[1] ?? "",
      path: /^ {2}path: "([^"]*)"/m.exec(body)?.[1] ?? "",
      shows: body.includes("component:"),
    });
  }
  const parents = new Set([...routes.values()].map(({ parent }) => parent));
  const full = (name: string): string => {
    const route = routes.get(name);
    return route === undefined ? "" : full(route.parent) + route.path;
  };
  // A route with others below it is a frame around them.
  return [...routes]
    .filter(([name, { shows }]) => shows && !parents.has(name))
    .map(([name]) => full(name));
}

it("has every screen of the app among those whose accessibility is tested", async () => {
  const routes = shownRoutes();
  expect(routes.length).toBeGreaterThan(20);
  expect(await testedRoutes()).toEqual(new Set(routes));
});
