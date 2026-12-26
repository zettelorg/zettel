import { readCode } from "./code";
import { parsePasted } from "./depth";
import { readFrames } from "./frames";
import { readInline } from "./inline";
import { removeJunk } from "./junk";
import { markTodos } from "./todos";
import { readWordLists } from "./wordLists";

/** In this order: a to-do reads its box before the boxes go, a callout its icon before pictures do. */
const STEPS: readonly ((root: HTMLElement) => void)[] = [
  markTodos,
  removeJunk,
  readWordLists,
  readInline,
  readCode,
  readFrames,
];

const TABLE_PART =
  /^(?:\s*<meta [^>]*>)*\s*<(?:thead|tbody|tfoot|caption|colgroup|col|tr|td|th)[\s>]/iu;

/**
 * HTML from another program, as HTML that the rules of our blocks read: what Notion, Google Docs,
 * Word, GitHub and Trilium say in their own ways is said in ours. Nothing is fetched and nothing is
 * run; the text is only parsed. Cleaning what is clean changes nothing.
 */
export function cleanHtml(html: string): string {
  // Cells copied out of a table come without one, and a parser would drop them.
  const whole = TABLE_PART.test(html) ? `<table>${html}</table>` : html;
  const body = parsePasted(whole);
  for (const step of STEPS) step(body);
  // White space around everything is nothing, and a second reading would drop it.
  return body.innerHTML.trim();
}
