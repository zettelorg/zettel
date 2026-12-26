// This module imports nothing, so that `tooling/profile-names.test.ts` can read it and compare its
// names with the rule that `ztl` has for the name of a profile.

/**
 * The names under which one token is connected: the profile of `ztl` that keeps it, the name of
 * the server in the program that is connected, and the variable for a program that reads the
 * token from one.
 *
 * Every token has its own. With one name for all, signing `ztl` in for a second program would
 * hand its token to the first one, which goes on under the same profile.
 */
export interface Names {
  /** For `ztl login --profile` and `ztl mcp --profile`: up to 64 letters, digits and hyphens. */
  profile: string;
  /** For `claude mcp add`, `codex mcp add` and a file with `mcpServers`. */
  server: string;
  /** An environment variable. */
  variable: string;
}

/** The part of the name that is kept, so that the whole stays well below what `ztl` takes. */
const LONGEST = 40;

const withoutHyphensAtTheEnds = (text: string) => text.replace(/^-+|-+$/g, "");

/** A word of lower-case letters, digits and single hyphens, as far as `text` has any. */
function plain(text: string): string {
  const letters = text
    .normalize("NFKD")
    // The accents that the line above has taken off their letters.
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-");
  return withoutHyphensAtTheEnds(letters);
}

/**
 * The names for a token, from what it is called and the last characters of the token itself, which
 * the list shows as "ends in". They are the same every time they are made, and plain words for a
 * shell, a TOML key and the programs that take them.
 */
export function namesOf({ name, last_four }: { name: string; last_four: string }): Names {
  const called = withoutHyphensAtTheEnds(plain(name).slice(0, LONGEST));
  const parts = [called === "" ? "token" : called, plain(last_four)];
  const profile = parts.filter((part) => part !== "").join("-");
  return {
    profile,
    server: `zettel-${profile}`,
    variable: `ZETTEL_TOKEN_${profile.toUpperCase().replaceAll("-", "_")}`,
  };
}
