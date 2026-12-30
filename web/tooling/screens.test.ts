import { readdirSync, readFileSync } from "node:fs";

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
  const files = ["entrances.ts", "routes.tsx"];
  const read = (file: string) =>
    readFileSync(new URL(`../src/app/${file}`, import.meta.url), "utf8");
  const source = files.map(read).join("\n");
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

/**
 * What is drawn in the place of the app, and so is no route of it: the pages of a public link, for
 * somebody without an account (`src/features/visitor`).
 */
const IN_PLACE_OF_THE_APP = ["/shared/$secret", "/shared/$secret/$pageId"];

it("looks at each part of the screens in a file of its own", () => {
  const e2e = new URL("../e2e/", import.meta.url);
  const source = readFileSync(new URL("support/a11y.ts", e2e), "utf8");
  const parts = /^export const parts = \[(.*)\] as const;$/m.exec(source)?.[1] ?? "";
  const files = [...parts.matchAll(/"(\w+)"/g)].map(([, part = ""]) => `a11y-${part}.spec.ts`);
  expect(files.length).toBeGreaterThan(1);
  expect(
    readdirSync(e2e)
      .filter((file) => file.startsWith("a11y"))
      .sort(),
  ).toEqual(files);
  for (const file of files) {
    const part = file.slice("a11y-".length, -".spec.ts".length);
    expect(readFileSync(new URL(file, e2e), "utf8")).toContain(`lookAtScreens("${part}");`);
  }
});

it("has every screen of the app among those whose accessibility is tested", async () => {
  const routes = shownRoutes();
  expect(routes.length).toBeGreaterThan(20);
  expect(await testedRoutes()).toEqual(new Set([...routes, ...IN_PLACE_OF_THE_APP]));
});
