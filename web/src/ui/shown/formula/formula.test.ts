import { expect, it } from "vitest";

import { allowed, LONGEST, MAX_PIECES } from "./allowed";
import { answer } from "./answer";
import { drawInto } from "./element";
import { ask, MAX_SOURCE, TOO_LONG } from "./formulas";
import type { Piece } from "./protocol";

const read = (source: string, isDisplay = false) => answer({ source, isDisplay });

function tagsIn(pieces: readonly Piece[]): string[] {
  return pieces.flatMap((piece) =>
    typeof piece === "string" ? [] : [piece.tag, ...tagsIn(piece.children)],
  );
}

const piecesOf = (source: string): Piece[] => {
  const got = read(source);
  if (got.is !== "read") throw new Error(got.words);
  return got.pieces;
};

it("reads a formula as elements of MathML", () => {
  const tags = tagsIn(piecesOf(String.raw`\frac{a}{\sqrt{b^2}}`));
  expect(tags[0]).toBe("math");
  expect(tags).toEqual(expect.arrayContaining(["mfrac", "msqrt", "msup", "mi", "mn"]));
});

it("says what is wrong with one, in one line", () => {
  const got = read(String.raw`\frac{a`);
  expect(got.is).toBe("mistaken");
  expect(got.is === "mistaken" && got.words).toMatch(/end of input/);
  expect(read(String.raw`\nothing`)).toMatchObject({ is: "mistaken" });
});

it.each([
  String.raw`\href{javascript:alert(1)}{x}`,
  String.raw`\href{https://example.org}{x}`,
  "\\url{https://example.org}",
  String.raw`\includegraphics{https://example.org/a.png}`,
  String.raw`\htmlClass{fixed inset-0}{x}`,
  String.raw`\class{fixed}{x}`,
  String.raw`\id{x}{y}`,
  String.raw`\style{background:url(https://example.org)}{x}`,
  String.raw`\data{a=b}{x}`,
  String.raw`\textcolor{url(https://example.org)}{x}`,
  "<img src=x onerror=alert(1)>",
  String.raw`\text{<script>alert(1)</script>}`,
])("makes no link, no picture and nothing that runs of %s", (source) => {
  const got = read(source);
  if (got.is === "mistaken") return;
  const everything = JSON.stringify(got.pieces.map(withoutText));
  expect(everything).not.toMatch(
    /href|src|url|javascript|onerror|example|fixed|"tag":"(?:a|img|script|style)"/,
  );
});

/** The elements without what they say: a text can say anything. */
function withoutText(piece: Piece): unknown {
  return typeof piece === "string" ? "" : { ...piece, children: piece.children.map(withoutText) };
}

it("keeps nothing of a tree that is not on its list, but the letters", () => {
  const tree = {
    type: "math",
    attributes: { href: "https://example.org", onclick: "alert(1)", width: "3em" },
    classes: ["tml-left", "fixed"],
    style: { color: "red", background: "url(x)", position: "absolute" },
    children: [
      { type: "a", attributes: { href: "x" }, children: [{ text: "here" }] },
      { type: "mi", attributes: { mathvariant: "url(x)" }, children: [{ text: "y" }] },
    ],
  };
  expect(allowed(tree)).toEqual([
    {
      tag: "math",
      attributes: [
        ["width", "3em"],
        ["class", "tml-left"],
      ],
      style: [
        ["color", "red"],
        ["position", "absolute"],
      ],
      children: ["here", { tag: "mi", attributes: [], style: [], children: ["y"] }],
    },
  ]);
});

/** Every attribute and style in it, as `name=value`. */
const drawnWith = (pieces: readonly Piece[]): string[] =>
  pieces.flatMap((piece) =>
    typeof piece === "string"
      ? []
      : [
          ...[...piece.attributes, ...piece.style].map(([name, value]) => `${name}=${value}`),
          ...drawnWith(piece.children),
        ],
  );

it.each([
  [String.raw`\rule{2em}{1pt}`, "mathbackground=black"],
  [String.raw`\colorbox{yellow}{x}`, "mathbackground=#FFFF00"],
  [String.raw`\textcircled{1}`, "class=textcircle"],
  [String.raw`\pmb{x}`, "font-weight=bold"],
  [String.raw`\mathscr{A}`, "class=mathscr"],
  [String.raw`\sfrac{1}{2}`, "class=special-fraction"],
  // A length in points is no shorter than one that goes by the font.
  [String.raw`\hspace{40pt}`, "width=39.8506pt"],
])("draws %s with %s", (source, name) => {
  expect(drawnWith(piecesOf(source))).toContain(name);
});

it("has no length that is longer than a formula may ask for, in any unit", () => {
  for (const unit of ["em", "ex", "mu", "pt", "mm", "cm", "in", "px", "bp", "pc", "dd", "cc"]) {
    const all = drawnWith(piecesOf(String.raw`\rule[-900${unit}]{900${unit}}{900${unit}}`)).join(
      " ",
    );
    for (const [, number, of] of all.matchAll(/([\d.]+)(em|ex|pt|px|mm|cm|in)\b/g)) {
      const most = Object.entries(LONGEST).find(([name]) => name === of)?.[1] ?? 0;
      expect(Number(number)).toBeLessThanOrEqual(most);
    }
  }
});

it("gives up on one that is made to be large", () => {
  const doubling = String.raw`\def\a{xxxxxxxxxx}\def\b{\a\a\a\a\a\a\a\a\a\a}\def\c{\b\b\b\b\b\b\b\b\b\b}\c\c\c\c\c\c\c\c\c\c`;
  expect(read(doubling)).toMatchObject({ is: "mistaken" });
  expect(read(String.raw`\def\a{\a\a}\a`)).toMatchObject({ is: "mistaken" });
  expect(read("x+".repeat(MAX_PIECES))).toMatchObject({ is: "mistaken" });
  expect(read("{".repeat(2_000) + "x" + "}".repeat(2_000)).is).toBeDefined();
});

it("asks nobody about one that is too long", async () => {
  const wanted = { source: "x".repeat(MAX_SOURCE + 1), isDisplay: false };
  expect(await ask(wanted).read).toEqual({ is: "mistaken", words: TOO_LONG });
});

it("draws a formula in the place of its source, at once the second time", async () => {
  const [first, second] = [document.createElement("span"), document.createElement("span")];
  const wanted = { source: "a^2", isDisplay: false };
  await new Promise<void>((resolve) => {
    drawInto(first, wanted, () => resolve());
    expect(first.textContent).toBe("a^2");
  });
  expect(first.querySelector("math msup")?.namespaceURI).toBe("http://www.w3.org/1998/Math/MathML");
  drawInto(second, wanted);
  expect(second.querySelector("msup")).not.toBeNull();
});
