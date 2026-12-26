import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import type { ApiErrorCode } from "@/api/types";
import { errorStatuses } from "@/test/error-statuses";

import {
  dialogFailure,
  errorAt,
  errorBeside,
  failureOf,
  refusals,
  refusalsAbout,
} from "./refusals";

function refused(
  code: ApiErrorCode,
  field: string | null = null,
  retryAfter: number | null = null,
) {
  const body = { code, message: `the server about ${code}`, field };
  return new ApiError(errorStatuses[code], body.message, body, retryAfter);
}

const known = refusals(["last_owner", "Make someone else an owner first."]);

describe("refusals", () => {
  it("lists the codes it explains, for the mutation's meta", () => {
    expect(known.handles).toEqual(["last_owner"]);
  });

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

  it("lists its codes without being told what they are about, for the mutation's meta", () => {
    expect(about.handles).toEqual(["last_owner", "conflict"]);
    expect(about.about("Family").handles).toBe(about.handles);
  });

  it("fills in what the sentence is about", () => {
    expect(about.about("Family").explain(refused("last_owner"))).toBe("Family needs an owner.");
    expect(about.about("Work").explain(refused("last_owner"))).toBe("Work needs an owner.");
    expect(about.about("Family").explain(refused("forbidden"))).toBeNull();
  });

  it("tells two refusals with one code apart by the field the server names", () => {
    const known = about.about("Family");
    expect(known.explain(refused("conflict", "name"))).toBe("The name is taken.");
    expect(known.explain(refused("conflict"))).toBe("It is full.");
  });
});

describe("failureOf", () => {
  it("is nothing while nothing failed", () => {
    expect(failureOf(null)).toBeNull();
    expect(failureOf(undefined)).toBeNull();
  });

  it("prefers the screen's own sentence", () => {
    expect(failureOf(refused("last_owner"), known)).toEqual({
      message: "Make someone else an owner first.",
      field: null,
    });
  });

  it("takes the server's sentence for a refusal that belongs next to the form", () => {
    expect(failureOf(refused("bad_request", "name"))).toEqual({
      message: "The server about bad_request",
      field: "name",
    });
  });

  it.each<[ApiErrorCode]>([["conflict"], ["forbidden"], ["internal"], ["unauthenticated"]])(
    "leaves %s to the toast or the sign-in dialog",
    (code) => {
      expect(failureOf(refused(code))).toBeNull();
    },
  );

  it("leaves a request that never arrived to the toast", () => {
    expect(failureOf(new TypeError("Failed to fetch"))).toBeNull();
  });

  it.each([
    [30, "Too many attempts. Wait 30 seconds, then try again."],
    [1, "Too many attempts. Wait 1 second, then try again."],
    [null, "Too many attempts. Wait a moment, then try again."],
  ])("says how long to wait after too many attempts (%s)", (seconds, message) => {
    expect(failureOf(refused("rate_limited", null, seconds))?.message).toBe(message);
  });
});

describe("where a failure is shown", () => {
  const aboutName = failureOf(refused("bad_request", "name"));
  const aboutNothing = failureOf(refused("bad_request"));

  it("goes to the input it names", () => {
    expect(errorAt(aboutName, "name")).toBe("The server about bad_request");
    expect(errorAt(aboutName, "slug")).toBeNull();
    expect(errorBeside(aboutName, ["name"])).toBeNull();
  });

  it("goes beside the form when it names no input the form has", () => {
    expect(errorBeside(aboutNothing, ["name"])).toBe("The server about bad_request");
    expect(errorBeside(aboutName, ["slug"])).toBe("The server about bad_request");
    expect(errorBeside(null, ["name"])).toBeNull();
  });
});

describe("dialogFailure", () => {
  it("gives a confirm dialog its sentence, whatever failed", () => {
    const say = dialogFailure(known);
    expect(say(refused("last_owner"))).toBe("Make someone else an owner first.");
    expect(say(refused("bad_request"))).toBe("The server about bad_request");
    expect(say(refused("internal"))).toBe("That did not work. Try again, or cancel.");
  });
});
