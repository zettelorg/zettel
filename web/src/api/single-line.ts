/**
 * What the server takes as text of one line: a title, a name, a label. The rules are the server's
 * (`zettel-api`, `is_forbidden`), and it is the server that checks. They are here as well so that
 * what somebody types or pastes can be put right in the field, instead of being refused later with
 * words about a character nobody can see. `tooling/single-line.test.ts` holds this file to the
 * API document, for every character there is.
 */

/** The longest title of a page, in characters. */
export const PAGE_TITLE_MAX = 500;

/**
 * The characters no text of one line may hold, as the document's `pattern` lists them: the
 * control characters, the separators of lines and paragraphs, and the marks that turn the
 * direction of the text around them.
 */
export const FORBIDDEN = String.raw`\u0000-\u001F\u007F-\u009F\u2028-\u202E\u2066-\u2069`;

const forbidden = new RegExp(`[${FORBIDDEN}]`, "gu");

/**
 * `text` as the server takes it on one line: what breaks a line or jumps, a tab or a line break,
 * becomes a space, so that the words it stood between stay apart. The rest of what is forbidden
 * shows nothing and is left out.
 */
export function onOneLine(text: string): string {
  return text.replace(forbidden, (character) => (/\s/u.test(character) ? " " : ""));
}

/**
 * `text` cut to `max` characters, and how many were cut off. A character is what the server
 * counts, a Unicode scalar value, so an emoji is one, and none is cut in two.
 */
export function fitted(text: string, max: number): { text: string; cut: number } {
  // A string is never longer in characters than in its own units.
  if (text.length <= max) return { text, cut: 0 };
  const characters = Array.from(text);
  if (characters.length <= max) return { text, cut: 0 };
  return { text: characters.slice(0, max).join(""), cut: characters.length - max };
}

/**
 * `text` as the title of a page that is made with it: on one line, without the white space around
 * it, and no longer than a title may be.
 */
export function asPageTitle(text: string): string {
  return fitted(onOneLine(text).trim(), PAGE_TITLE_MAX).text;
}
