import type { Node } from "@tiptap/pm/model";

import { parseHref, parseWebLink } from "@/api/href";

import { type LinkShow, linkShowOf } from "./kinds";

/** Spaces beside the link, which a person leaves there while typing. */
const ONLY_SPACES = /^ *$/;

/**
 * The address of a line that is one link to another site and nothing else: there is text, and every
 * letter of it is under that link, but for spaces beside it. What the text says and how it looks
 * does not matter. The server reads a line by the same rule (`OneLink::of`), and the pages that both
 * are tested with hold lines of either sort.
 */
export function onlyLink(line: Node): string | null {
  let found: string | null = null;
  for (let index = 0; index < line.childCount; index++) {
    const piece = line.child(index);
    if (!piece.isText) return null;
    const link = piece.marks.find((mark) => mark.type.name === "link");
    const href = parseHref(link?.attrs["href"]);
    if (href === null && ONLY_SPACES.test(piece.text ?? "")) continue;
    if (href === null || (found !== null && found !== href)) return null;
    found = href;
  }
  return parseWebLink(found);
}

/** A line that shows its link as something else, and where that leads. */
export interface ShownLink {
  show: LinkShow;
  href: string;
}

/** What a block shows of its link, or `null` for one that is a line of text like any other. */
export function shownLink(block: Node): ShownLink | null {
  const show = linkShowOf(block.attrs["kind"]);
  // Nearly every block is asked this with every letter typed in it, and is done here.
  if (show === null || block.type.name !== "textBlock") return null;
  const href = onlyLink(block);
  return href === null ? null : { show, href };
}
