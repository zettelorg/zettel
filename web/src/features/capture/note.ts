import { limits } from "@/api/limits";
import { asPageTitle } from "@/api/single-line";
import type { Block, PageVersion, WriteBody } from "@/api/types";

const LINES = /\r\n?|\n/;

/**
 * The title of a note: what was typed as one, or else the first line of the text that says
 * something, so that a note which was written in a hurry is not one more page without a name.
 */
export function titleOf({ title, text }: { title: string; text: string }): string {
  const typed = asPageTitle(title);
  if (typed !== "") return typed;
  return asPageTitle(text.split(LINES).find((line) => line.trim() !== "") ?? "");
}

/**
 * The text of a note as the blocks of a page: a paragraph for each line that says something. The
 * text is plain, so nothing in it is read as Markdown, and a line is the same letters on the page.
 */
export function paragraphsOf(text: string): Block[] {
  return text
    .split(LINES)
    .map((line) => line.trimEnd())
    .filter((line) => line.trim() !== "")
    .map(paragraph);
}

function paragraph(line: string): Block {
  const text = [{ type: "text" as const, text: line, marks: [] }];
  return { id: null, indent: 0, content: { type: "paragraph", text } };
}

/**
 * What is sent to put `blocks` into the page of a note: they take the place of what is there, so
 * a text that is sent twice is there once. `expected` is the version of the page that was read
 * for it, and nothing is written over another one. There is no way to leave it out: also a page that
 * was made for this note can have been found and written in before its text comes.
 */
export function textOf(blocks: Block[], expected: PageVersion): WriteBody {
  return { mode: "replace", blocks, expected };
}

/** The line that a block is, if it is a paragraph of plain text as a note makes them. */
function lineOf({ indent, content }: Block): string | null {
  if (indent !== 0 || content.type !== "paragraph") return null;
  const plain = content.text.every((piece) => piece.type === "text" && piece.marks.length === 0);
  if (!plain) return null;
  return content.text.map((piece) => (piece.type === "text" ? piece.text : "")).join("");
}

/** Whether nothing is written in a page: no block, or none but paragraphs without a letter. */
export function isBlank(there: readonly Block[]): boolean {
  return there.every((block) => lineOf(block) === "");
}

/** Whether a page holds the text of a note and nothing else: the same lines, as plain paragraphs. */
export function isTextOf(there: readonly Block[], note: readonly Block[]): boolean {
  const lines = note.map(lineOf);
  return (
    there.length === lines.length &&
    there.every((block, at) => {
      const line = lineOf(block);
      return line !== null && line === lines[at];
    })
  );
}

/** How long the version of a page is, as it is sent. */
const VERSION_CHARS = 48;

const whole = new Intl.NumberFormat("en");

/**
 * Why a note was not saved, in words for the person who wrote it, when that is known: nothing
 * was sent, or the page that was made for it is not its page any more.
 */
export class NotSaved extends Error {
  constructor(why: string) {
    super(`Not saved. ${why}`);
    this.name = "NotSaved";
  }
}

/**
 * Fails for a text that the server would refuse for its size. It is asked before the page is
 * made: the title goes first, and a page that got its title and never its text is half a note.
 */
export function mustFit(blocks: Block[]): void {
  if (blocks.length > limits.page_blocks) {
    const [most, has] = [whole.format(limits.page_blocks), whole.format(blocks.length)];
    throw new NotSaved(`A page holds ${most} paragraphs, and this text has ${has}.`);
  }
  // As `textOf` makes it, with the room that a version takes.
  const sized = { mode: "replace", blocks, expected: "0".repeat(VERSION_CHARS) };
  const bytes = new TextEncoder().encode(JSON.stringify(sized)).length;
  if (bytes > limits.body_request_bytes) {
    throw new NotSaved("This text is too long for one page.");
  }
}
