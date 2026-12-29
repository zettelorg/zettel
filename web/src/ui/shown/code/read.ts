import "./tokens.css";

import { type Grammar, languageOf } from "./languages";
import type { TokenKind } from "./tokens";

/** Longer code than this is shown plain: reading it again at every key would be felt. */
export const LONGEST_HIGHLIGHTED = 20_000;

/**
 * The grammar that reads code of this language and length, or `null` for code that stays plain: one
 * that names no language, or one there is no grammar for, or that is too long. The editor and a page
 * that is only read ask this one rule.
 */
export const readBy = (language: unknown, length: number): Grammar | null =>
  length > LONGEST_HIGHLIGHTED ? null : (languageOf(language)?.grammar ?? null);

/**
 * The class a piece of a kind is drawn with. `tokens.css` has the colour of each, and comes with this
 * file to whoever draws code: the editor, and a text that is only read.
 */
export const tokenClass = (kind: TokenKind): string => `tok-${kind}`;
