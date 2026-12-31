import { describe, expect, it } from "vitest";

import { compileErrors } from "./compile";

const NOT_ASSIGNABLE = 2322;
const WRONG_ARGUMENT = 2345;
/** An argument that lacks a property, with exactOptionalPropertyTypes. */
const UNKNOWN_PROPERTY = 2353;

const prelude = `
  import { createRequest } from "./api/client";
  import type { Info } from "./api/types";
  interface Routes {
    "GET /info": { path: null; query: null; body: null; response: Info };
    "PATCH /infos/{id}": { path: { id: string }; query: { after: string | null }; body: Info; response: null };
  }
  const request = createRequest<Routes>();
  declare const info: Info;
  const path = { id: "1" };
  const query = { after: null };
`;

describe("request", () => {
  it.each([
    [
      "exactly the parts of the route",
      `void request("PATCH /infos/{id}", { path, query, body: info });`,
    ],
    ["nothing for a route that takes nothing", `void request("GET /info", {});`],
    ["the route's own answer", `export const got: Promise<Info> = request("GET /info", {});`],
    [
      "null for a 204",
      `export const none: Promise<null> = request("PATCH /infos/{id}", { path, query, body: info });`,
    ],
  ])("accepts %s", (_what, code) => {
    expect(compileErrors(prelude + code)).toEqual([]);
  });

  it.each([
    ["a missing path", `void request("PATCH /infos/{id}", { query, body: info });`, WRONG_ARGUMENT],
    ["a missing query", `void request("PATCH /infos/{id}", { path, body: info });`, WRONG_ARGUMENT],
    ["a missing body", `void request("PATCH /infos/{id}", { path, query });`, WRONG_ARGUMENT],
    ["a missing input", `void request("GET /info");`, 2554],
    [
      "a missing field",
      `void request("PATCH /infos/{id}", { path, query, body: { name: "x", ui: null, link_previews: "on", embeds: "on" } });`,
      2741,
    ],
    [
      "a part the route does not take",
      `void request("GET /info", { body: info });`,
      NOT_ASSIGNABLE,
    ],
    ["a part no route has", `void request("GET /info", { headers: {} });`, UNKNOWN_PROPERTY],
    ["an unknown route", `void request("GET /nope", {});`, WRONG_ARGUMENT],
    [
      "another answer",
      `export const got: Promise<string> = request("GET /info", {});`,
      NOT_ASSIGNABLE,
    ],
  ])("refuses %s", (_what, code, error) => {
    expect(compileErrors(prelude + code)).toEqual([error]);
  });
});
