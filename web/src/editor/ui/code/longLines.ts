import type { Node } from "@tiptap/pm/model";

import { AS_HTML, WRAP } from "../../schema/codeBlock";

/** The button above the code, and the entry in the menu of the block. */
export const WRAP_LINES = "Wrap lines";

/** Whether the long lines of a block of code are broken where it ends. */
export const isWrapped = ({ attrs }: Node): boolean => attrs["longLines"] === WRAP;

/** What `longLines` is stored as. That they scroll is not written. */
export const longLinesOf = (wrapped: boolean): typeof WRAP | null => (wrapped ? WRAP : null);

/** Whether a block is code that is read as code. HTML has its lines in what it shows, and its source is only written. */
export const hasLongLines = ({ type, attrs }: Node): boolean =>
  type.name === "codeBlock" && attrs["view"] !== AS_HTML;
