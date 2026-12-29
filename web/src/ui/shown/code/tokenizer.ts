import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import csharp from "highlight.js/lib/languages/csharp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import kotlin from "highlight.js/lib/languages/kotlin";
import lua from "highlight.js/lib/languages/lua";
import markdown from "highlight.js/lib/languages/markdown";
import nix from "highlight.js/lib/languages/nix";
import php from "highlight.js/lib/languages/php";
import python from "highlight.js/lib/languages/python";
import ruby from "highlight.js/lib/languages/ruby";
import rust from "highlight.js/lib/languages/rust";
import sql from "highlight.js/lib/languages/sql";
import swift from "highlight.js/lib/languages/swift";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import { createLowlight } from "lowlight";

import "./tokens.css";

import type { Grammar } from "./languages";
import { kindOf, type Token, type TokenKind, type Tokenize } from "./tokens";

/**
 * The grammars, under the names the highlighter knows them by: one grammar reads another inside
 * itself by that name, as HTML reads the script in it.
 */
const grammars = {
  bash,
  c,
  cpp,
  csharp,
  css,
  diff,
  dockerfile,
  go,
  ini,
  java,
  javascript,
  json,
  kotlin,
  lua,
  markdown,
  nix,
  php,
  python,
  ruby,
  rust,
  sql,
  swift,
  typescript,
  xml,
  yaml,
} satisfies Record<Grammar, unknown>;

const lowlight = createLowlight(grammars);

type Piece = ReturnType<typeof lowlight.highlight>["children"][number];

/** The kind an element names: the first of its classes that is drawn. */
function named(piece: Piece): TokenKind | null {
  const classes: unknown = piece.type === "element" ? piece.properties.className : null;
  if (!Array.isArray(classes)) return null;
  for (const name of classes) {
    const kind = typeof name === "string" ? kindOf(name) : null;
    if (kind) return kind;
  }
  return null;
}

/** Walks the pieces in the order of the code. The innermost piece with a kind says what text is. */
function collect(
  pieces: readonly Piece[],
  kind: TokenKind | null,
  from: number,
  tokens: Token[],
): number {
  let at = from;
  for (const piece of pieces) {
    if (piece.type === "text") {
      const to = at + piece.value.length;
      if (kind && to > at) tokens.push({ from: at, to, kind });
      at = to;
    } else if (piece.type === "element") {
      at = collect(piece.children, named(piece) ?? kind, at, tokens);
    }
  }
  return at;
}

/** The pieces of the code that are drawn in a colour of their own. */
export const tokenize: Tokenize = (grammar, code) => {
  const tokens: Token[] = [];
  collect(lowlight.highlight(grammar, code).children, null, 0, tokens);
  return tokens;
};
