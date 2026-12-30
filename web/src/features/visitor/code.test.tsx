import { waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { LONGEST_HIGHLIGHTED, tokenClass } from "@/ui/shown/code/read";
import { tokenize } from "@/ui/shown/code/tokenizer";

import { open, S, secret, shared } from "./testing";

const code = (language: string | null, text: string): PublicBlock => ({
  indent: 0,
  content: { type: "code", language, long_lines: "scroll", text },
});

const RUST = 'fn main() {\n    let name = "Ana"; // who\n    println!("{name}");\n}';

/** Somebody without an account opens a page with these blocks. */
function visit(...blocks: PublicBlock[]) {
  mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks }) });
  return open(`/shared/${secret}`);
}

const codes = (container: HTMLElement) => [...container.querySelectorAll("pre code")];

/** The pieces that are drawn in a colour of their own: the class and the text of each. */
const drawn = (place: Element) =>
  [...place.querySelectorAll("span")].map((piece) => [piece.className, piece.textContent]);

async function coloured(container: HTMLElement): Promise<Element> {
  await waitFor(() => expect(container.querySelector("pre code span")).not.toBeNull());
  const [first] = codes(container);
  if (!first) throw new Error("There is no code");
  return first;
}

describe("code on the page of a public link", () => {
  it("is in the colours of the editor: the same pieces of the same kinds, and the text as it was typed", async () => {
    const { container } = visit(code("rust", RUST));
    const shown = await coloured(container);
    const pieces = tokenize("rust", RUST);
    expect(pieces.length).toBeGreaterThan(5);
    expect(drawn(shown)).toEqual(
      pieces.map(({ from, to, kind }) => [tokenClass(kind), RUST.slice(from, to)]),
    );
    expect(drawn(shown)).toContainEqual(["tok-keyword", "fn"]);
    expect(drawn(shown)).toContainEqual(["tok-string", '"Ana"']);
    expect(shown.textContent).toBe(RUST);
  });

  it("is never read as markup: what looks like an element is text in an element of ours", async () => {
    const smuggling =
      '<img src="https://evil.example/p.png" onerror="alert(1)"><script>alert(1)</script>';
    const { container } = visit(code("html", smuggling));
    const shown = await coloured(container);
    expect(shown.textContent).toBe(smuggling);
    expect(container.querySelector("article img, article script, [onerror]")).toBeNull();
    for (const piece of shown.querySelectorAll("*")) {
      expect(piece.localName).toBe("span");
      expect(piece.getAttributeNames()).toEqual(["class"]);
    }
  });

  it("stays as it was typed in a language that the editor has no grammar for, in none, and when it is too long", async () => {
    const long = `// ${"x".repeat(LONGEST_HIGHLIGHTED)}`;
    const { container } = visit(
      code("rust", RUST),
      code("klingon", "fn main() {}"),
      code(null, "fn main() {}"),
      code("rust", long),
    );
    await coloured(container);
    const [, unknown, none, tooLong] = codes(container);
    for (const plain of [unknown, none, tooLong]) expect(plain?.querySelector("span")).toBeNull();
    expect(tooLong?.textContent).toBe(long);
  });
});
