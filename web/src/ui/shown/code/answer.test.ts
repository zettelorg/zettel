import { describe, expect, it, vi } from "vitest";

import { answer } from "./answer";
import { TOKEN_KINDS } from "./tokens";
import { tokenize } from "./tokenizer";

vi.mock(import("./tokenizer"), async (original) => {
  const real = await original();
  return { ...real, tokenize: vi.fn(real.tokenize) };
});

const RUST = 'fn main() {\n    let name = "Ana"; // who\n}';

describe("what the worker makes of code", () => {
  it("is where its pieces are and which of the few kinds each is, and nothing of its text", () => {
    const pieces = answer({ grammar: "rust", code: RUST });
    expect(pieces?.length).toBeGreaterThan(3);
    for (const piece of pieces ?? []) {
      expect(Object.keys(piece).sort()).toEqual(["from", "kind", "to"]);
      expect(TOKEN_KINDS).toContain(piece.kind);
      expect(piece.from).toBeLessThan(piece.to);
      expect(piece.to).toBeLessThanOrEqual(RUST.length);
    }
    const [first] = pieces ?? [];
    expect(first && RUST.slice(first.from, first.to)).toBe("fn");
  });

  it("is nothing when the grammar gives up on the code, and no failure", () => {
    vi.mocked(tokenize).mockImplementationOnce(() => {
      throw new Error("The grammar gave up");
    });
    expect(answer({ grammar: "rust", code: RUST })).toBeNull();
  });
});
