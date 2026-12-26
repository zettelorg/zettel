import { readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

/** The value at `keys` in parsed JSON, or `undefined`. */
function dig(json: unknown, ...keys: string[]): unknown {
  return keys.reduce<unknown>(
    (value, key) =>
      typeof value === "object" && value !== null
        ? new Map<string, unknown>(Object.entries(value)).get(key)
        : undefined,
    json,
  );
}

/** How `routes.ts` would write a schema: `Info` or `Info[]`. */
function typeName(schema: unknown): string | undefined {
  if (dig(schema, "type") === "array") return `${typeName(dig(schema, "items")) ?? "unknown"}[]`;
  const ref = dig(schema, "$ref");
  return typeof ref === "string" ? ref.replace("#/components/schemas/", "") : undefined;
}

/** The type the server documents for a successful `GET path`. */
function documented(doc: unknown, path: string): string | undefined {
  const ok = dig(doc, "paths", path, "get", "responses", "200");
  return typeName(dig(ok, "content", "application/json", "schema"));
}

/** Every way `routes` differs from the OpenAPI document. */
function problems(routes: string, doc: unknown): string[] {
  const imported = /import type \{([^}]*)\} from "\.\/types";/.exec(routes)?.[1];
  const body = /interface GetRoutes \{\n([^]*?)\n\}/.exec(routes)?.[1];
  // Without these the check would pass by finding nothing to check.
  if (imported === undefined) return [`no import of type names from "./types"`];
  if (body === undefined || body.trim() === "") return ["no routes in `interface GetRoutes`"];
  const names = new Set(imported.split(",").map((name) => name.trim()));
  return body
    .split("\n")
    .filter((line) => line.trim() !== "")
    .flatMap((line) => {
      const [, path, type] = /^ {2}"([^"]+)": (\w+(?:\[\])?);$/.exec(line) ?? [];
      if (path === undefined || type === undefined) return [`not a route: ${line.trim()}`];
      if (!names.has(type.replace("[]", ""))) return [`${path}: ${type} is not from ./types`];
      const want = documented(doc, path);
      return want === type ? [] : [`${path}: ${type}, but the server documents ${String(want)}`];
    });
}

const doc: unknown = JSON.parse(read("../../api/openapi.json"));

describe("GetRoutes", () => {
  it("matches api/openapi.json", () => {
    const source = read("../src/api/routes.ts");
    expect(source).toContain('  "/api/health": Health;\n');
    expect(problems(source, doc)).toEqual([]);
  });

  it.each([
    ['"/api/info": Health;', "/api/info: Health, but the server documents Info"],
    ['"/api/me/sessions": Info;', "/api/me/sessions: Info, but the server documents SessionInfo[]"],
    ['"/api/nope": Info;', "/api/nope: Info, but the server documents undefined"],
    ['"/api/info": Mine;', "/api/info: Mine is not from ./types"],
    ['"/api/info": { name: string };', 'not a route: "/api/info": { name: string };'],
  ])("refuses %s", (line, problem) => {
    const routes = `import type { Health, Info } from "./types";\nexport interface GetRoutes {\n  ${line}\n}\n`;
    expect(problems(routes, doc)).toEqual([problem]);
  });

  it.each([
    ["an empty file", "", `no import of type names from "./types"`],
    [
      "another declaration",
      `import type { Info } from "./types";\nexport type GetRoutes = {\n  "/api/info": Mine;\n};\n`,
      "no routes in `interface GetRoutes`",
    ],
    [
      "an empty interface",
      `import type { Info } from "./types";\nexport interface GetRoutes {\n\n}\n`,
      "no routes in `interface GetRoutes`",
    ],
  ])("refuses %s", (_what, routes, problem) => {
    expect(problems(routes, doc)).toEqual([problem]);
  });
});
