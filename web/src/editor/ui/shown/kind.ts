import type { Node } from "@tiptap/pm/model";

import { AS_HTML, MERMAID } from "../../schema/codeBlock";

/** Code that is shown as what it makes. */
export type ShownKind = "html" | "mermaid";

/** What a block of code is shown as, or `null` when it is shown as code. */
export function shownAs({ attrs }: Node): ShownKind | null {
  if (attrs["view"] === AS_HTML) return "html";
  return attrs["language"] === MERMAID ? "mermaid" : null;
}
