import type { Grammar } from "./languages";

/** What a piece of code is drawn as. Each is a class `tok-<kind>` in `tokens.css`. */
export const TOKEN_KINDS = [
  "keyword",
  "string",
  "comment",
  "number",
  "title",
  "type",
  "attr",
  "meta",
  "added",
  "removed",
  "strong",
  "emphasis",
] as const;

export type TokenKind = (typeof TOKEN_KINDS)[number];

/** A stretch of a block's code, counted from the start of its text. */
export interface Token {
  from: number;
  to: number;
  kind: TokenKind;
}

/** Reads code of one language. It is loaded when a page first has code to read. */
export type Tokenize = (grammar: Grammar, code: string) => readonly Token[];

/** The many names a grammar gives its pieces, as the few kinds that are drawn differently. */
const KINDS: Record<string, TokenKind> = {
  keyword: "keyword",
  "selector-tag": "keyword",
  operator: "keyword",
  string: "string",
  regexp: "string",
  code: "string",
  link: "string",
  comment: "comment",
  quote: "comment",
  number: "number",
  literal: "number",
  symbol: "number",
  bullet: "number",
  title: "title",
  section: "title",
  name: "title",
  "selector-id": "title",
  "selector-class": "title",
  type: "type",
  built_in: "type",
  attr: "attr",
  attribute: "attr",
  property: "attr",
  variable: "attr",
  "template-variable": "attr",
  "selector-attr": "attr",
  "selector-pseudo": "attr",
  meta: "meta",
  doctag: "meta",
  tag: "meta",
  punctuation: "meta",
  addition: "added",
  deletion: "removed",
  strong: "strong",
  emphasis: "emphasis",
};

/** The kind for a name such as `hljs-keyword`, or `null` for one that is drawn as plain code. */
export const kindOf = (scope: string): TokenKind | null =>
  scope.startsWith("hljs-") ? (KINDS[scope.slice(5)] ?? null) : null;
