import { describe, expect, it } from "vitest";

import {
  address,
  bearerValue,
  direct,
  header,
  installLine,
  loginLine,
  MASK,
  viaZtl,
  ztlPrograms,
  type Line,
  type Target,
} from "./connect-lines";
import { namesOf } from "./profile-name";

const origin = "https://notes.example.org";
const token = `ztl_pat_${"cd".repeat(32)}12345678`;
const reader: Target = {
  origin,
  workspace: "family",
  names: namesOf({ name: "Reader", last_four: "a1b2" }),
};
const writer: Target = { ...reader, names: namesOf({ name: "Whole allowed", last_four: "9f0c" }) };

describe("the lines that go through ztl", () => {
  const all = (target: Target): Line[] => [
    installLine,
    loginLine(target),
    ...ztlPrograms.map((program) => viaZtl[program](target.names)),
  ];

  it("sign in under the profile of the token, and ask for the token itself", () => {
    expect(loginLine(reader).copied).toBe(
      'ztl login --profile reader-a1b2 --server "https://notes.example.org" --workspace family',
    );
  });

  // zsh takes [ and ] for a pattern, and says "no matches found".
  it("quote the address, which may be one of IPv6", () => {
    const local = loginLine({ ...reader, origin: "http://[::1]:8080" });
    expect(local.copied).toContain('--server "http://[::1]:8080"');
  });

  it("start ztl mcp under the same profile, as a server with a name of its own", () => {
    expect(viaZtl.claude_code(reader.names).copied).toBe(
      "claude mcp add --scope user zettel-reader-a1b2 -- ztl mcp --profile reader-a1b2 --tools all",
    );
    expect(viaZtl.codex(reader.names).copied).toBe(
      "codex mcp add zettel-reader-a1b2 -- ztl mcp --profile reader-a1b2",
    );
    expect(JSON.parse(viaZtl.claude_desktop(reader.names).copied)).toEqual({
      mcpServers: {
        "zettel-reader-a1b2": {
          command: "ztl",
          args: ["mcp", "--profile", "reader-a1b2", "--tools", "all"],
        },
      },
    });
    expect(JSON.parse(viaZtl.other(reader.names).copied)).toEqual({
      mcpServers: {
        "zettel-reader-a1b2": { command: "ztl", args: ["mcp", "--profile", "reader-a1b2"] },
      },
    });
  });

  // One profile for all would give the first program the token of the second.
  it("never share a profile or a server name between two tokens", () => {
    // As a word of a command, or as one of the arguments in a file.
    const profiles = (target: Target) =>
      all(target).flatMap((line) =>
        [...line.copied.matchAll(/--profile(?:", "| )([a-z0-9-]+)/g)].map(([, name]) => name),
      );
    // The line that signs in, and one for each program.
    expect(profiles(reader)).toHaveLength(1 + ztlPrograms.length);
    expect(new Set(profiles(reader))).toEqual(new Set(["reader-a1b2"]));
    expect(new Set(profiles(writer))).toEqual(new Set(["whole-allowed-9f0c"]));
    for (const program of ztlPrograms) {
      expect(viaZtl[program](writer.names).copied).not.toContain("reader-a1b2");
      expect(viaZtl[program](writer.names).copied).toContain("zettel-whole-allowed-9f0c");
    }
  });

  // Claude Code keeps a server for one folder unless it is told otherwise.
  it("add the server to Claude Code for every folder", () => {
    expect(viaZtl.claude_code(reader.names).copied).toContain("--scope user");
    expect(direct.claudeCode(reader, token).copied).toContain("--scope user");
  });

  it("never hold a token, and copy exactly what they show", () => {
    for (const line of all(reader)) {
      expect(line.copied).toBe(line.shown);
      expect(line.copied).not.toContain("ztl_pat_");
    }
  });
});

describe("the lines without ztl", () => {
  it("give the address of the connection, with every tool for Claude", () => {
    expect(address(origin, "all").copied).toBe("https://notes.example.org/api/mcp?tools=all");
    expect(address(origin, "core").copied).toBe("https://notes.example.org/api/mcp");
  });

  it("copy the token in the header and in the commands, and show none of them with it", () => {
    expect(header(token).copied).toBe(`Authorization: Bearer ${token}`);
    expect(header(token).shown).toBe(`Authorization: Bearer ${MASK}`);
    expect(direct.claudeCode(reader, token).copied).toBe(
      `claude mcp add --transport http --scope user zettel-reader-a1b2 "https://notes.example.org/api/mcp?tools=all" --header "Authorization: Bearer ${token}"`,
    );
    expect(direct.codexVariable(reader, token).copied).toBe(
      `export ZETTEL_TOKEN_READER_A1B2="${token}"`,
    );
    const lines = [
      header(token),
      direct.claudeCode(reader, token),
      direct.codexVariable(reader, token),
    ];
    for (const line of lines) expect(line.shown).not.toContain(token);
  });

  // claude.ai sends a value under "Request headers" as it is, and adds nothing.
  it("give the value of the header alone, with Bearer in it, for a form that asks for name and value", () => {
    expect(bearerValue(token).copied).toBe(`Bearer ${token}`);
    expect(bearerValue(token).shown).toBe(`Bearer ${MASK}`);
    expect(bearerValue(null).copied).toBe(`Bearer ${MASK}`);
  });

  it("tell Codex where the server is and which variable holds the token, and not the token", () => {
    expect(direct.codexAdd(reader).copied).toBe(
      'codex mcp add zettel-reader-a1b2 --url "https://notes.example.org/api/mcp" --bearer-token-env-var ZETTEL_TOKEN_READER_A1B2',
    );
  });

  it("keep the token out of the addresses, which end up in logs", () => {
    expect(address(origin, "all").copied).not.toContain("ztl_pat_");
  });

  it("copy what they show once the token is gone, for the person to fill in", () => {
    expect(header(null).copied).toBe(`Authorization: Bearer ${MASK}`);
    expect(direct.claudeCode(reader, null).copied).toBe(direct.claudeCode(reader, null).shown);
    expect(direct.codexVariable(reader, null).copied).toBe(
      `export ZETTEL_TOKEN_READER_A1B2="${MASK}"`,
    );
  });
});
