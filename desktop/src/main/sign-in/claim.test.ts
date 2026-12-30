import { describe, expect, it } from "vitest";

import type { Answer } from "../server.ts";

import { endOf } from "./claim.ts";
import { NOBODY_KNOWS } from "./request.ts";

const answered = (body: string | null, status = 200): Answer => ({
  kind: "answered",
  status,
  body,
});

describe("what the server says to a code", () => {
  it.each([
    ['{"end":"signed_in"}', { kind: "signed_in" }],
    ['{"end":"asked"}', { kind: "asked" }],
    ['{"end":"refused","why":"expired"}', { kind: "refused", why: "expired" }],
    ['{"end":"refused","why":"../x"}', NOBODY_KNOWS],
    ['{"end":"refused"}', NOBODY_KNOWS],
    ['{"end":"something new"}', NOBODY_KNOWS],
    ["{}", NOBODY_KNOWS],
    ["null", NOBODY_KNOWS],
    ["<html>", NOBODY_KNOWS],
  ])("%s", (body, end) => {
    expect(endOf(answered(body))).toEqual(end);
  });

  it.each([
    ["a refusal", answered('{"end":"signed_in"}', 403)],
    ["a failure", answered(null, 503)],
    ["more than one line", answered(null)],
    ["another place", { kind: "sent_on" } as const],
  ])("is no sign-in when it is %s", (_what, answer) => {
    expect(endOf(answer)).toEqual(NOBODY_KNOWS);
  });
});
