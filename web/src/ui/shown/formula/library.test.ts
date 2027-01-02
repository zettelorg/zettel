import { expect, it } from "vitest";

import { _environments as environments } from "temml/src/defineEnvironment.js";
import { _macros as macros } from "temml/src/defineMacro.js";
import functions from "temml/src/functions.js";
import symbols from "temml/src/symbols.js";

import { REFUSED } from "@/test/refused-in-formulas";

import { allowed } from "./allowed";
import { treeOf } from "./answer";

/**
 * **Every command that the library has is drawn here**, and what the list of `allowed.ts` leaves out of it is one of `REFUSED`.
 */
const left = new Map<string, string>();
/** Draws it in both sizes, and notes what the list leaves out. Says whether the library can read it. */
function isDrawn(source: string): boolean {
  let isRead = false;
  for (const isDisplay of [true, false]) {
    let tree: unknown;
    try {
      tree = treeOf({ source, isDisplay });
    } catch {
      continue;
    }
    isRead = true;
    allowed(tree, (kind, what) => {
      if (!left.has(`${kind} ${what}`)) left.set(`${kind} ${what}`, source);
    });
  }
  return isRead;
}

/** Whether the library can read any of them. All are drawn. */
const isAnyDrawn = (sources: readonly string[]): boolean =>
  sources.map(isDrawn).some((isRead) => isRead);

/** Commands that stand for nothing by themselves, each in a formula that has it. */
const EXAMPLES: Record<string, string> = {
  "\\bordermatrix": String.raw`\bordermatrix{a&b\cr c&d}`,
  "\\matrix": String.raw`\matrix{a&b\cr c&d}`,
  "\\@char": String.raw`\char"61`,
  "\\char": String.raw`\char"61`,
  "\\definecolor": String.raw`\definecolor{own}{HTML}{ff0000}\color{own}x`,
  "\\global": String.raw`\global\def\a{x}\a`,
  "\\def": String.raw`\def\a#1{#1}\a{x}`,
  "\\gdef": String.raw`\gdef\a{x}\a`,
  "\\edef": String.raw`\edef\a{x}\a`,
  "\\xdef": String.raw`\xdef\a{x}\a`,
  "\\newcommand": String.raw`\newcommand{\a}{x}\a`,
  "\\renewcommand": String.raw`\renewcommand{\alpha}{x}\alpha`,
  "\\providecommand": String.raw`\providecommand{\a}{x}\a`,
  "\\left": String.raw`\textcolor{red}{\left(x\middle|y\right)}`,
  "\\middle": String.raw`\left(\frac12\middle|y\right)`,
  "\\right": String.raw`\color{red}\left(x\color{blue}y\right)z`,
  "\\begin": String.raw`\begin{matrix}a\end{matrix}`,
  "\\end": String.raw`\begin{matrix}a\end{matrix}`,
  "\\(": String.raw`\text{\(x\)}`,
  "\\)": String.raw`\text{\(x\)}`,
  $: String.raw`\text{$x$}`,
  "\\sideset": String.raw`\sideset{_a^b}{_c^d}\sum`,
  "\\pres@cript": String.raw`\prescript{a}{b}{C}`,
  "\\sfrac": String.raw`\sfrac{1}{2}`,
  "environment bordermatrix": String.raw`\bordermatrix{a&b\cr c&d}`,
  "\\bgroup": String.raw`\bgroup x\egroup`,
  "\\egroup": String.raw`\bgroup x\egroup`,
  "\\tmspace": String.raw`x\,y`,
};

/** What the library refuses, or has only for itself. */
const NEVER_DRAWN: Record<string, string> = {
  "\\class": "not trusted",
  "\\id": "not trusted",
  "\\style": "not trusted",
  "\\data": "not trusted",
  "\\includegraphics": "not trusted",
  "\\]": "the end of what begins elsewhere",
  "text \\th": "the library names it for a text, and cannot read it there",
};

const argument = (type: string | null | undefined, words: string): string => {
  if (type === "size") return "{2em}";
  return type === "raw" ? "{red}" : `{${words}}`;
};

/** A command with what it takes, by what the library says of it, in each of the places where it can stand. */
function usesOf(name: string): string[] {
  const command = functions[name];
  if (!command) return [];
  const { numArgs, numOptionalArgs, argTypes, infix } = command;
  const options = numOptionalArgs === 0 ? [""] : ["", "[y]", "[b]", "[2pt]"];
  return ["x", "f", "xyzuv", String.raw`\frac{1}{2}`, "("].flatMap((words) =>
    options.flatMap((option) => {
      const args = Array.from({ length: numArgs }, (_, at) =>
        argument(argTypes?.[at + numOptionalArgs], words),
      ).join("");
      const use = infix ? `a${name}${args} b` : `${name}${option}${words === "(" ? "(" : args} `;
      return [
        use,
        `${use}^2_1`,
        String.raw`\text{a ${use} b}`,
        String.raw`\color{blue} ${use}`,
        String.raw`{\scriptstyle ${use}}`,
        String.raw`\begin{matrix}${use} & 1\end{matrix}`,
      ];
    }),
  );
}

const spaced = (name: string): string => (/^\\[a-zA-Z@]/.test(name) ? `${name} ` : name);

const missing = (names: readonly string[], uses: (name: string) => readonly string[]): string[] =>
  names.filter((name) => {
    const isSeen = isAnyDrawn(uses(name));
    const example = EXAMPLES[name];
    return !(example === undefined ? isSeen : isDrawn(example)) && !(name in NEVER_DRAWN);
  });

it("draws every command of the library, and leaves out of it only what it refuses on purpose", () => {
  expect(missing(Object.keys(functions), usesOf)).toEqual([]);
  const sizes = ["", "{c|c:l}", "[r]", "{2}", "{l}"];
  const rows = [
    String.raw`a & b \\[20pt] c & d`,
    String.raw`\hline a & b \\ \hdashline c & d \tag{3}`,
    String.raw`a \\ b`,
    String.raw`A @>a>b> B \\ @VcVdV @AAA \\ C @= D @<<< E @| F`,
  ];
  const kinds = Object.keys(environments).map((name) => `environment ${name}`);
  expect(
    missing(kinds, (kind) => {
      const name = kind.replace("environment ", "");
      return sizes.flatMap((size) =>
        rows.map((row) => String.raw`\begin{${name}}${size}${row}\end{${name}}`),
      );
    }),
  ).toEqual([]);
  expect(
    missing(Object.keys(macros), (name) => {
      const use = spaced(name);
      return [use, `${use}{x}`, `${use}{x}{y}`, `${use}{x}{y}{z}`, `${use}{2em}`, `a ${use} b`];
    }),
  ).toEqual([]);
  expect(
    missing(Object.keys(symbols.math), (name) => {
      const use = spaced(name);
      return [`a ${use} b`, use, `${use}^2`, `${use}x`];
    }),
  ).toEqual([]);
  expect(
    missing(
      Object.keys(symbols.text).map((name) => `text ${name}`),
      (name) => [String.raw`\text{a ${spaced(name.slice(5))} b}`],
    ),
  ).toEqual([]);
  expect([...left].filter(([what]) => !(what in REFUSED))).toEqual([]);
}, 60_000);
