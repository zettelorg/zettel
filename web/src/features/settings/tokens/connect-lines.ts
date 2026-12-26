import type { Names } from "./profile-name";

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

/**
 * A line with the token in it. Without the token, as when the lines are looked up again later,
 * it copies what it shows, and the person puts their token in its place.
 */
function withToken(label: string, text: (token: string) => string, token: string | null): Line {
  return { label, shown: text(MASK), copied: text(token ?? MASK) };
}

/** Where the server is, which workspace the token is for, and what it is connected as. */
export interface Target {
  /** `https://notes.example.org`, without a path. */
  origin: string;
  /** The workspace's address, as in `/w/family`. */
  workspace: string;
  names: Names;
}

/**
 * Where `ztl` can be downloaded. There is no such place yet: the day there is one, its address
 * goes here, and the pages then offer `ztl` first, with a link in place of the line that builds it.
 */
export const ztl: { download: string | null } = { download: null };

/** Until then `ztl` is built in a copy of Zettel's code. The line is the one in `docs/ztl.md`. */
export const installLine = plain(
  "Build and install ztl",
  "mise x -- cargo install --locked --path crates/cli",
);

/**
 * Signs `ztl` in under the profile of this token. It asks for the token, which the person pastes:
 * so the token is in no command, no history of the shell and no settings file of the program that
 * is connected. The address is quoted, because zsh takes the brackets of an IPv6 address for a
 * pattern.
 */
export function loginLine({ origin, workspace, names }: Target): Line {
  return plain(
    "Sign ztl in",
    `ztl login --profile ${names.profile} --server "${origin}" --workspace ${workspace}`,
  );
}

/** A program that can start another one and talk to it. */
export type ZtlProgram = "claude_code" | "claude_desktop" | "codex" | "other";

export const ztlPrograms = [
  "claude_code",
  "claude_desktop",
  "codex",
  "other",
] as const satisfies ZtlProgram[];

/** What a file with `mcpServers` gets for this token. */
function serversFile({ profile, server }: Names, more: readonly string[]): string {
  const args = ["mcp", "--profile", profile, ...more].map((word) => `"${word}"`).join(", ");
  return `{ "mcpServers": { "${server}": { "command": "ztl", "args": [${args}] } } }`;
}

/**
 * How each program is told to start `ztl mcp` with the profile of this token. Claude loads a
 * tool's description only when it needs it, so it can have all of them (`--tools all`); the others
 * get the usual dozen and find the rest by asking. Claude Code keeps a server for the folder it
 * was added in unless it is told `--scope user`.
 */
export const viaZtl: Record<ZtlProgram, (names: Names) => Line> = {
  claude_code: ({ profile, server }) =>
    plain(
      "Add Zettel to Claude Code",
      `claude mcp add --scope user ${server} -- ztl mcp --profile ${profile} --tools all`,
    ),
  claude_desktop: (names) =>
    plain("What goes into the file", serversFile(names, ["--tools", "all"])),
  codex: ({ profile, server }) =>
    plain("Add Zettel to Codex", `codex mcp add ${server} -- ztl mcp --profile ${profile}`),
  other: (names) => plain("For a file with “mcpServers”", serversFile(names, [])),
};

/** The address of the connection for AI clients. `all` is for Claude: see `viaZtl`. */
function endpoint(origin: string, tools: "core" | "all"): string {
  return tools === "all" ? `${origin}/api/mcp?tools=all` : `${origin}/api/mcp`;
}

export const address = (origin: string, tools: "core" | "all"): Line =>
  plain("Address", endpoint(origin, tools));

const bearer = (secret: string) => `Authorization: Bearer ${secret}`;

/** The whole header, for whatever asks for one. claude.ai does not: it takes the token alone. */
export const header = (token: string | null): Line => withToken("Header", bearer, token);

/**
 * The value of the header alone, for a form that asks for the name and the value apart, as
 * claude.ai's does under "Request headers": it sends the value as it is, so "Bearer" is part of it.
 */
export const bearerValue = (token: string | null): Line =>
  withToken("Value of the header “authorization”", (secret) => `Bearer ${secret}`, token);

/** What a program is given that reaches the server by itself, without `ztl`. */
export const direct = {
  /** One command. The address is quoted, because zsh takes `?` for a pattern. */
  claudeCode: ({ origin, names }: Target, token: string | null): Line =>
    withToken(
      "Add Zettel to Claude Code",
      (secret) =>
        `claude mcp add --transport http --scope user ${names.server} "${endpoint(origin, "all")}" --header "${bearer(secret)}"`,
      token,
    ),
  /** Codex is told which variable holds the token, and never the token. */
  codexAdd: ({ origin, names }: Target): Line =>
    plain(
      "Add Zettel to Codex",
      `codex mcp add ${names.server} --url "${endpoint(origin, "core")}" --bearer-token-env-var ${names.variable}`,
    ),
  codexVariable: ({ names }: Target, token: string | null): Line =>
    withToken(
      "The variable with the token",
      (secret) => `export ${names.variable}="${secret}"`,
      token,
    ),
};
