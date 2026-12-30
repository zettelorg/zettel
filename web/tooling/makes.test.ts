import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { MAKES } from "../src/api/makes";

const openapi: unknown = JSON.parse(
  readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8"),
);

const entries = (value: unknown): [string, unknown][] =>
  typeof value === "object" && value !== null ? Object.entries(value) : [];
const at = (value: unknown, name: string): unknown =>
  entries(value).find(([key]) => key === name)?.[1];

/** The routes that answer 201: those that make something. One that is not built makes nothing yet. */
const making = entries(at(openapi, "paths")).flatMap(([path, methods]) => {
  const post = at(methods, "post");
  const makes = at(at(post, "responses"), "201") !== undefined;
  return makes && at(post, "x-not-built") !== true ? [`POST ${path}`] : [];
});

/** Those that are not sent again under the same name, each with the reason. */
const LEFT_OUT: Record<string, string> = {
  "POST /api/setup": "there is one, and its password is written down nowhere",
  "POST /api/admin/users/{user_id}/reset-link":
    "nothing is typed, and a new link ends the last one",
  "POST /api/admin/sso/scim/secret": "nothing is typed, and a new secret ends the last one",
  "POST /api/admin/assistant/connections": "the key of the provider is written down nowhere",
  "POST /api/workspaces/{workspace_id}/assistant/conversations": "it begins empty",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/comments":
    "for programs: the app starts a thread, or answers in one",
  "POST /api/workspaces/{workspace_id}/imports": "a file: one import runs at a time",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/files":
    "a file: one that no block names is seen nowhere",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/fetch":
    "for programs, which name their changes themselves",
  "POST /api/workspaces/{workspace_id}/pages/{page_id}/duplicate":
    "nothing is typed, and whoever asks for a second copy wants one",
};

it("has every route that makes something either sent once or left out for a reason", () => {
  expect([...MAKES, ...Object.keys(LEFT_OUT)].toSorted()).toEqual(making.toSorted());
});
