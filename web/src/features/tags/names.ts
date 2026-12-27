import { limits } from "@/api/limits";
import type { BlockColor } from "@/api/types";
import { tagColors } from "@/ui";

/**
 * What somebody typed as the name of a tag, in the form the server keeps names in: composed, on
 * one line, without white space around it. `null` when nothing is left.
 */
export function nameOf(typed: string): string | null {
  const name = typed
    .normalize("NFC")
    .replace(/[\t\n\r\u2028\u2029]+/gu, " ")
    .trim();
  return name === "" ? null : name;
}

/**
 * How a name is compared: two tags of a workspace may not differ in case only. A sigma at the end
 * of a Greek word is written in a form of its own, which the server does not tell from the other.
 */
export const folded = (name: string): string =>
  name.normalize("NFC").toLowerCase().replaceAll("ς", "σ");

export const sameName = (one: string, other: string): boolean => folded(one) === folded(other);

/**
 * Whether two names differ by nothing but how a language writes its capital and small letters.
 * Wider than `sameName`, and only for choosing among tags that the server has said are the same:
 * its rules for letters are its own, and this does not know all of them.
 */
export const alike = (one: string, other: string): boolean =>
  folded(one.toUpperCase()) === folded(other.toUpperCase());

/** Whether a name has more characters than a tag's may have. */
export const tooLong = (name: string): boolean => Array.from(name).length > limits.tag_name_chars;

/**
 * The colour a tag gets when it is made here. It is sent with the name, so what is shown at once
 * is what is stored. The same name gets the same one every time.
 */
export function colorFor(name: string): BlockColor {
  let sum = 0;
  for (const character of folded(name)) sum = (sum * 31 + (character.codePointAt(0) ?? 0)) % 9973;
  return tagColors[sum % tagColors.length] ?? "grey";
}
