import { describe, expect, it } from "vitest";

import { toldBy } from "./listener.ts";
import { same, Secrets } from "./secrets.ts";

const STATE = "ab".repeat(32);
const CODE = "cd".repeat(32);
const PORT = 49_152;

/** What somebody asks for, as the listener reads it. */
const from = (url: string, more: { method?: string; host?: string } = {}) =>
  toldBy(
    { method: "GET", host: `127.0.0.1:${String(PORT)}`, ...more, url },
    { port: PORT, state: STATE },
  );

describe("what counts as the answer of the browser", () => {
  it("is a code or a word, with the state of this sign-in", () => {
    expect(from(`/?state=${STATE}&code=${CODE}`)).toEqual({ kind: "code", code: CODE });
    expect(from(`/?error=cancelled&state=${STATE}`)).toEqual({ kind: "error", why: "cancelled" });
  });

  it.each([
    ["no state", `/?code=${CODE}`],
    ["the state of another sign-in", `/?state=${"ac".repeat(32)}&code=${CODE}`],
    ["an empty state", `/?state=&code=${CODE}`],
    ["a part of the state", `/?state=${STATE.slice(2)}&code=${CODE}`],
    ["the state in other letters", `/?state=${STATE.toUpperCase()}&code=${CODE}`],
    ["the state twice", `/?state=${STATE}&state=${STATE}&code=${CODE}`],
    ["nothing with it", `/?state=${STATE}`],
    ["two codes", `/?state=${STATE}&code=${CODE}&code=${CODE}`],
    ["a code and a word", `/?state=${STATE}&code=${CODE}&error=cancelled`],
    ["a code that is none", `/?state=${STATE}&code=x`],
    ["another path", `/x?state=${STATE}&code=${CODE}`],
    ["another address in the place of a path", `http://example.com/?state=${STATE}&code=${CODE}`],
    ["what is no address", "//"],
  ])("is nothing with %s", (_what, url) => {
    expect(from(url)).toBeNull();
  });

  it("is nothing that was sent in another way, or to another name of this computer", () => {
    const good = `/?state=${STATE}&code=${CODE}`;
    for (const method of ["POST", "HEAD", "OPTIONS"]) expect(from(good, { method })).toBeNull();
    // A page can have a name of its own lead here.
    for (const host of ["localhost:49152", "evil.test:49152", "127.0.0.1", "127.0.0.1:80", ""]) {
      expect(from(good, { host }), host).toBeNull();
    }
  });
});

describe("what the app makes for one sign-in", () => {
  it("is new each time, and the browser gets the hash and never the secret", () => {
    const [one, two] = [new Secrets(), new Secrets()];
    for (const part of ["verifier", "challenge", "state"] as const) {
      expect(one[part]).toMatch(/^[0-9a-f]{64}$/);
      expect(one[part]).not.toBe(two[part]);
    }
    expect(new Set([one.verifier, one.challenge, one.state]).size).toBe(3);
  });

  it("compares only what can be one of them", () => {
    expect(same(STATE, STATE)).toBe(true);
    expect(same(STATE, CODE)).toBe(false);
    expect(same("", "")).toBe(false);
    expect(same("x", "x")).toBe(false);
  });
});
