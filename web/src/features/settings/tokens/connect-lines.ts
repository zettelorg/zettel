/**
 * The lines a person copies to connect a program: what is shown, and what the button copies. The
 * two differ only where the token itself is part of the line.
 */
export interface Line {
  /** What the line is for, as the label of its field. */
  label: string;
  shown: string;
  copied: string;
}

/** What stands for the token on the screen. It looks like one, and no token ends like this. */
export const MASK = "ztl_pat_…";

/** A line without a secret in it. */
const plain = (label: string, text: string): Line => ({ label, shown: text, copied: text });

/** Where the server is and which workspace the token is for. */
export interface Target {
  /** `https://notes.example.org`, without a path. */
  origin: string;
  /** The workspace's address, as in `/w/family`. */
  workspace: string;
}

/**
 * Until `ztl` can be downloaded, it is built in a copy of Zettel's code. The line is the one in
 * `docs/ztl.md`.
 */
export const installLine = plain(
  "Install ztl, in a copy of Zettel's code",
  "mise x -- cargo install --locked --path crates/cli",
);

/**
 * Signs `ztl` in. It asks for the token, which the person pastes: so the token is in no command,
 * no history of the shell and no settings file of the program that is connected.
 */
export function loginLine({ origin, workspace }: Target): Line {
  return plain("Sign ztl in", `ztl login --server ${origin} --workspace ${workspace}`);
}

/** A program that can start another one and talk to it. */
export type LocalClient = "claude_code" | "claude_desktop" | "codex";

/**
 * How each program is told to start `ztl mcp`. Claude loads a tool's description only when it
 * needs it, so it can have all of them (`--tools all`); the others get the usual dozen and find
 * the rest by asking.
 */
export const localLines: Record<LocalClient, Line> = {
  claude_code: plain("Claude Code", "claude mcp add zettel -- ztl mcp --tools all"),
  claude_desktop: plain(
    "Claude Desktop, in its file of MCP servers",
    '{ "mcpServers": { "zettel": { "command": "ztl", "args": ["mcp", "--tools", "all"] } } }',
  ),
  codex: plain("Codex", "codex mcp add zettel -- ztl mcp"),
};

export const localOrder = [
  "claude_code",
  "claude_desktop",
  "codex",
] as const satisfies LocalClient[];

/** The address of the connection for AI clients. `tools` is `all` for Claude: see `localLines`. */
function endpoint(origin: string, tools: "core" | "all"): string {
  return tools === "all" ? `${origin}/api/mcp?tools=all` : `${origin}/api/mcp`;
}

/**
 * A line with the token in it. Without the token, as when the lines are looked up again later,
 * it copies what it shows, and the person puts their token in its place.
 */
function withToken(label: string, text: (token: string) => string, token: string | null): Line {
  return { label, shown: text(MASK), copied: text(token ?? MASK) };
}

/** What a service on the internet, or a program without `ztl`, needs. */
export interface RemoteLines {
  /** For Claude. */
  address: Line;
  /** For everything else, which sees the usual tools and finds the others by asking. */
  plainAddress: Line;
  header: Line;
  /** Claude Code in one command, for a computer without `ztl`. */
  claudeCode: Line;
}

export function remoteLines(origin: string, token: string | null): RemoteLines {
  const header = (secret: string) => `Authorization: Bearer ${secret}`;
  return {
    address: plain("Address, for Claude", endpoint(origin, "all")),
    plainAddress: plain("Address, for other services", endpoint(origin, "core")),
    header: withToken("Header", header, token),
    claudeCode: withToken(
      "Claude Code, without ztl",
      (secret) =>
        `claude mcp add --transport http zettel "${endpoint(origin, "all")}" --header "${header(secret)}"`,
      token,
    ),
  };
}
