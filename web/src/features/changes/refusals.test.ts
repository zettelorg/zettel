import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import type { ApiErrorCode } from "@/api/types";
import { errorStatuses } from "@/test/error-statuses";

import { problemIn, refusals, refusalsAbout, said, shownHere } from "./refusals";

function refused(
  code: ApiErrorCode,
  field: string | null = null,
  retryAfter: number | null = null,
) {
  const body = { code, message: `the server about ${code}`, field, made: null };
  return new ApiError(errorStatuses[code], body.message, body, retryAfter);
}

const known = refusals(["last_owner", "Make someone else an owner first."]);

describe("refusals", () => {
  it("explains only its own codes", () => {
    expect(known.explain(refused("last_owner"))).toBe("Make someone else an owner first.");
    expect(known.explain(refused("conflict"))).toBeNull();
    expect(known.explain(new TypeError("Failed to fetch"))).toBeNull();
  });
});

describe("refusalsAbout", () => {
  const about = refusalsAbout<string>(
    ["last_owner", (workspace) => `${workspace} needs an owner.`],
    ["conflict", (_workspace, field) => (field === "name" ? "The name is taken." : "It is full.")],
  );

  it("fills in what the sentence is about", () => {
    expect(about.about("Family").explain(refused("last_owner"))).toBe("Family needs an owner.");
    expect(about.about("Work").explain(refused("last_owner"))).toBe("Work needs an owner.");
    expect(about.about("Family").explain(refused("forbidden"))).toBeNull();
  });

  it("tells two refusals with one code apart by the field the server names", () => {
    const sentences = about.about("Family");
    expect(sentences.explain(refused("conflict", "name"))).toBe("The name is taken.");
    expect(sentences.explain(refused("conflict"))).toBe("It is full.");
  });
});

describe("shownHere", () => {
  it("is what a mutation's meta says so that no toast repeats the screen", () => {
    expect(shownHere).toEqual({ handles: "form" });
  });
});

describe("problemIn", () => {
  const words = { inputs: { name: "name" } } as const;

  it("is nothing while nothing failed", () => {
    expect(problemIn(null, words)).toBeNull();
    expect(problemIn(undefined, words)).toBeNull();
  });

  it("puts the server's sentence at the input the server names", () => {
    expect(problemIn(refused("bad_request", "name"), words)).toEqual({
      at: "name",
      message: "The server about bad_request",
    });
  });

  it("puts a failure about no input of the form beside the form", () => {
    expect(problemIn(refused("bad_request", "slug"), words)?.at).toBe("form");
  });

  it.each([
    ["no answer came", new TypeError("Failed to fetch")],
    ["the server broke over it", refused("internal")],
  ])("never says to try again when %s: nobody knows whether it was done", (_what, error) => {
    const problem = problemIn(error, words);
    expect(problem).toEqual({
      at: "form",
      message:
        "We don't know if this went through. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    });
    expect(problem?.message).not.toMatch(/try again/i);
  });

  it("says it in the form's own words where it has them, beside the form", () => {
    const unknown = "We don't know if your password was changed. Try the new one.";
    expect(problemIn(refused("internal", "name"), { ...words, unknown })).toEqual({
      at: "form",
      message: unknown,
    });
    // A refusal is a refusal, whatever the form would say about a lost answer.
    expect(problemIn(refused("bad_request", "name"), { ...words, unknown })?.message).toBe(
      "The server about bad_request",
    );
  });

  it("prefers the screen's own sentence, at the same place", () => {
    const taken = refusals(["conflict", "The name is taken."]);
    expect(problemIn(refused("conflict", "name"), words, taken)).toEqual({
      at: "name",
      message: "The name is taken.",
    });
  });

  it("says how long to wait after too many attempts", () => {
    expect(problemIn(refused("rate_limited", null, 30), words)?.message).toBe(
      "Too many attempts. Wait 30 seconds, then try again.",
    );
  });

  it.each<[ApiErrorCode]>([["unauthenticated"], ["reauthenticate"]])(
    "leaves %s to the sign-in dialog",
    (code) => {
      expect(problemIn(refused(code), words)).toBeNull();
    },
  );
});

describe("said", () => {
  it("gives a dialog or a line above a list its sentence, whatever failed", () => {
    expect(said(refused("last_owner"), known)).toBe("Make someone else an owner first.");
    expect(said(refused("bad_request"))).toBe("The server about bad_request");
    expect(said(refused("internal"), known)).toBe("Something went wrong on the server. Try again.");
    expect(said(refused("unauthenticated"))).toBe("Sign in again, then try once more.");
  });
});
