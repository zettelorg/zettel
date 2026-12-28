/**
 * What the empty page in a frame says to the page around it: all of it, and each is a few bytes.
 * `crates/server/src/sandbox/shell.html` says the same four, and a test compares the two. Nothing here
 * needs a page, so that test can read it.
 */
export type Said =
  /** It is there, and waits for a source. */
  | { is: "ready" }
  /** The source stands there. `hasScript`: something in it would run on another page, and does not here. */
  | { is: "drawn"; hasScript: boolean }
  | { is: "height"; height: number }
  /** The reader has pressed the key that leads out. */
  | { is: "leave" };

/** The parts that each of them has, and no other. */
export const SAID_PARTS = {
  ready: ["is"],
  drawn: ["hasScript", "is"],
  height: ["height", "is"],
  leave: ["is"],
} as const satisfies Record<Said["is"], readonly string[]>;

const hasOnly = (data: object, parts: readonly string[]): boolean => {
  const given = Object.keys(data).toSorted();
  return given.length === parts.length && given.every((name, at) => name === parts[at]);
};

function read(data: object, is: unknown): Said | null {
  switch (is) {
    case "ready":
      return { is: "ready" };
    case "leave":
      return { is: "leave" };
    case "drawn":
      return "hasScript" in data && typeof data.hasScript === "boolean"
        ? { is: "drawn", hasScript: data.hasScript }
        : null;
    case "height": {
      const height = "height" in data ? data.height : null;
      return typeof height === "number" && Number.isFinite(height)
        ? { is: "height", height }
        : null;
    }
    default:
      return null;
  }
}

/** Reads what a frame said. `null` for whatever is not exactly one of them, which is then dropped. */
export function readSaid(data: unknown): Said | null {
  if (typeof data !== "object" || data === null || !("is" in data)) return null;
  const said = read(data, data.is);
  return said !== null && hasOnly(data, SAID_PARTS[said.is]) ? said : null;
}
