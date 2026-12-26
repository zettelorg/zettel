import { describe, expect, it } from "vitest";

import type { Phase } from "./machine";
import { saveStateOf, UNSAVED_AFTER, type Saving } from "./save-state";

const live: Phase = { is: "live", writing: { is: "open" } };
const unsent = { text: "words", others: 1 };

const say = (changes: Partial<Saving>) =>
  saveStateOf({
    phase: live,
    shown: true,
    signedOut: false,
    since: null,
    apart: null,
    storage: "ok",
    now: 10_000,
    unsent: () => unsent,
    ...changes,
  });

describe("what a page says about its changes", () => {
  it("is nothing until the text is there", () => {
    expect(say({ shown: false, phase: { is: "joining" } })).toEqual({ is: "opening" });
  });

  it("is Saved only while no change waits", () => {
    expect(say({})).toEqual({ is: "saved" });
    expect(say({ since: 9999 }).is).not.toBe("saved");
    expect(say({ since: 0 }).is).not.toBe("saved");
  });

  it("with nothing to save, says after two seconds without a connection that others may not be seen", () => {
    const offline: Phase = { is: "offline", waiting: "retry" };
    const lost = 10_000 - UNSAVED_AFTER;
    expect(say({ phase: offline, apart: lost + 1 })).toEqual({ is: "saved" });
    expect(say({ phase: offline, apart: lost })).toEqual({ is: "cut_off", why: "offline" });
    // Its own words come first: they are what could be lost.
    expect(say({ phase: offline, apart: lost, since: 9999 })).toEqual({ is: "saving" });
    expect(say({ phase: offline, apart: 0, since: 0 })).toMatchObject({ why: "offline" });
  });

  it("is Saving for two seconds, and Not saved from then on", () => {
    expect(say({ since: 10_000 - UNSAVED_AFTER + 1 })).toEqual({ is: "saving" });
    expect(say({ since: 10_000 - UNSAVED_AFTER })).toEqual({
      is: "unsaved",
      since: 8000,
      why: "slow",
    });
  });

  it("says at once that the server has no room for more of this account, and that as the reason", () => {
    const room: Phase = { is: "offline", waiting: "room" };
    expect(say({ phase: room, apart: 10_000 })).toEqual({ is: "cut_off", why: "room" });
    expect(say({ phase: room, apart: 0, since: 9999 })).toEqual({ is: "saving" });
    expect(say({ phase: room, apart: 0, since: 0 })).toMatchObject({ is: "unsaved", why: "room" });
  });

  it("names the reason: no connection before a server that cannot store", () => {
    const since = 0;
    expect(say({ since, storage: "degraded" })).toMatchObject({ why: "storage" });
    expect(say({ since, storage: "degraded", phase: { is: "joining" } })).toMatchObject({
      why: "offline",
    });
    expect(say({ since, phase: { is: "offline", waiting: "sign_in" } })).toMatchObject({
      why: "offline",
    });
  });

  it("says that changes were not saved when the server takes none", () => {
    const refused: Phase = { is: "live", writing: { is: "refused", reason: "not_allowed" } };
    expect(say({ since: 9999, phase: refused })).toEqual({ is: "stopped", why: "refused", unsent });
    // Nothing waits: there is nothing to say.
    expect(say({ phase: refused })).toEqual({ is: "saved" });
  });

  it("says why a page view has stopped, also before its text was there", () => {
    const stopped: Phase = { is: "stopped", why: "invalid" };
    expect(say({ phase: stopped, shown: false })).toEqual({
      is: "stopped",
      why: "invalid",
      unsent,
    });
  });

  it("says that the session has ended, whatever waits, and never that the connection is gone", () => {
    expect(say({ signedOut: true })).toEqual({ is: "signed_out" });
    expect(
      say({ signedOut: true, since: 0, phase: { is: "offline", waiting: "sign_in" } }),
    ).toEqual({
      is: "signed_out",
    });
    // A page that has stopped says why it stopped, which is the older trouble.
    expect(say({ signedOut: true, phase: { is: "stopped", why: "invalid" } }).is).toBe("stopped");
  });
});
