import { describe, expect, it } from "vitest";

import { namesOf } from "./profile-name";

const token = (name: string, last_four = "a1b2") => ({ name, last_four });

describe("the names a token is connected under", () => {
  it("are made from its name and the end of the token, so that two tokens never share them", () => {
    expect(namesOf(token("Claude Code on the laptop"))).toEqual({
      profile: "claude-code-on-the-laptop-a1b2",
      server: "zettel-claude-code-on-the-laptop-a1b2",
      variable: "ZETTEL_TOKEN_CLAUDE_CODE_ON_THE_LAPTOP_A1B2",
    });
    // The same name twice, as "one token per program" does not forbid.
    expect(namesOf(token("Reader", "9f0c")).profile).not.toBe(namesOf(token("Reader")).profile);
  });

  it("stay the same for a token, whatever else there is", () => {
    expect(namesOf(token("Reader"))).toEqual(namesOf(token("Reader")));
  });

  // What a shell, a TOML key, `ztl --profile` and `claude mcp add` all take as one plain word.
  it.each([
    "Reader; rm -rf ~",
    "$(curl evil.example)",
    "`id`",
    "\"quoted\" & 'more'",
    "--scope user",
    "a b\tc\nd",
    "Küche für Jörg",
    "日本語",
    "   ",
    "x".repeat(100),
    "[profiles.home]",
  ])("are plain words for a token called %j", (name) => {
    const { profile, server, variable } = namesOf(token(name, "A_-!"));
    expect(profile).toMatch(/^[a-z0-9][a-z0-9-]{0,63}$/);
    expect(server).toMatch(/^zettel-[a-z0-9-]{1,57}$/);
    expect(variable).toMatch(/^ZETTEL_TOKEN_[A-Z0-9_]+$/);
    expect(profile.endsWith("-")).toBe(false);
  });

  it("keep what can be kept of a name, and say something for one with nothing in it", () => {
    expect(namesOf(token("Küche für Jörg")).profile).toBe("kuche-fur-jorg-a1b2");
    expect(namesOf(token("日本語")).profile).toBe("token-a1b2");
    expect(namesOf(token("x".repeat(100))).profile).toBe(`${"x".repeat(40)}-a1b2`);
  });
});
