import { describe, expect, it } from "vitest";

import {
  installLine,
  localLines,
  localOrder,
  loginLine,
  MASK,
  remoteLines,
  type Line,
} from "./connect-lines";

const origin = "https://notes.example.org";
const token = `ztl_pat_${"cd".repeat(32)}12345678`;

describe("the lines for a program on this computer", () => {
  const target = { origin, workspace: "family" };
  const lines: Line[] = [installLine, loginLine(target), ...localOrder.map((it) => localLines[it])];

  it("say where the server is and which workspace, and leave the token to be asked for", () => {
    expect(loginLine(target).copied).toBe(
      "ztl login --server https://notes.example.org --workspace family",
    );
  });

  it("start ztl mcp, with every tool for Claude", () => {
    expect(localLines.claude_code.copied).toBe("claude mcp add zettel -- ztl mcp --tools all");
    expect(localLines.codex.copied).toBe("codex mcp add zettel -- ztl mcp");
    expect(JSON.parse(localLines.claude_desktop.copied)).toEqual({
      mcpServers: { zettel: { command: "ztl", args: ["mcp", "--tools", "all"] } },
    });
  });

  it("never hold a token, and copy exactly what they show", () => {
    for (const line of lines) {
      expect(line.copied).toBe(line.shown);
      expect(line.copied).not.toContain("ztl_pat_");
    }
  });
});

describe("the lines for a service on the internet", () => {
  const lines = remoteLines(origin, token);

  it("give the address of the connection, with every tool for Claude", () => {
    expect(lines.address.copied).toBe("https://notes.example.org/api/mcp?tools=all");
    expect(lines.plainAddress.copied).toBe("https://notes.example.org/api/mcp");
  });

  it("copy the token in the header and in the command, and show neither with it", () => {
    expect(lines.header.copied).toBe(`Authorization: Bearer ${token}`);
    expect(lines.header.shown).toBe(`Authorization: Bearer ${MASK}`);
    expect(lines.claudeCode.copied).toBe(
      `claude mcp add --transport http zettel "https://notes.example.org/api/mcp?tools=all" --header "Authorization: Bearer ${token}"`,
    );
    const all: Line[] = [lines.address, lines.plainAddress, lines.header, lines.claudeCode];
    for (const line of all) expect(line.shown).not.toContain(token);
  });

  it("keeps the token out of the addresses, which end up in logs", () => {
    expect(lines.address.copied).not.toContain(token);
    expect(lines.plainAddress.copied).not.toContain(token);
  });

  it("copies what it shows once the token is gone, for the person to fill in", () => {
    const later = remoteLines(origin, null);
    expect(later.header.copied).toBe(`Authorization: Bearer ${MASK}`);
    expect(later.claudeCode.copied).toBe(later.claudeCode.shown);
  });
});
