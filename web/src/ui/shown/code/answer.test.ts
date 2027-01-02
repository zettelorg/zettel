import { describe, expect, it, vi } from "vitest";

import { answer, MOST_PIECES } from "./answer";
import { type Token, TOKEN_KINDS } from "./tokens";
import { tokenize } from "./tokenizer";

vi.mock(import("./tokenizer"), async (original) => {
  const real = await original();
  return { ...real, tokenize: vi.fn(real.tokenize) };
});

const RUST = 'fn main() {\n    let name = "Ana"; // who\n}';

/** So many pieces, of one sign each. */
const pieces = (count: number): Token[] =>
  Array.from({ length: count }, (_, at) => ({ from: 2 * at, to: 2 * at + 1, kind: "number" }));

describe("what the worker makes of code", () => {
  it("is where its pieces are and which of the few kinds each is, and nothing of its text", () => {
    const pieces = answer({ grammar: "rust", code: RUST });
    if (typeof pieces === "string") throw new Error(pieces);
    expect(pieces.length).toBeGreaterThan(3);
    for (const piece of pieces) {
      expect(Object.keys(piece).sort()).toEqual(["from", "kind", "to"]);
      expect(TOKEN_KINDS).toContain(piece.kind);
      expect(piece.from).toBeLessThan(piece.to);
      expect(piece.to).toBeLessThanOrEqual(RUST.length);
    }
    const [first] = pieces;
    expect(first && RUST.slice(first.from, first.to)).toBe("fn");
  });

  it("is nothing for code of more pieces than a page should have to draw, and all of them for one piece fewer", () => {
    vi.mocked(tokenize).mockReturnValueOnce(pieces(MOST_PIECES));
    expect(answer({ grammar: "json", code: "any" })).toHaveLength(MOST_PIECES);
    vi.mocked(tokenize).mockReturnValueOnce(pieces(MOST_PIECES + 1));
    expect(answer({ grammar: "json", code: "any" })).toBe("many");
  });

  it("is nothing when the grammar gives up on the code, and no failure", () => {
    vi.mocked(tokenize).mockImplementationOnce(() => {
      throw new Error("The grammar gave up");
    });
    expect(answer({ grammar: "rust", code: RUST })).toBe("unread");
  });
});
