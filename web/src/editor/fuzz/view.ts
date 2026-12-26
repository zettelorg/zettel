import type { Node } from "@tiptap/pm/model";

import { originalId } from "../collab/blocks";
import { idOf } from "../flat/model";
import { TRACKED } from "./trace";

/** One place where a page shows a character. */
export interface Sighting {
  /** Id of the block. A copy that was renamed counts as the block it was copied from. */
  block: string;
  /** Counts the blocks, and the cells of a table. */
  holder: number;
  /** Counts the characters of the page. */
  at: number;
  isItalic: boolean;
  /** Code has no marks. */
  isCode: boolean;
  /** Whether it is the description of an image, and not text. */
  isAlt: boolean;
  /** Whether it is a page link, which stands beside the text and not in it. */
  isLink: boolean;
}

/** What a page shows, by character. A page link and a description count as their characters. */
export type View = ReadonlyMap<string, readonly Sighting[]>;

function contentOf(node: Node): { text: string; isAlt: boolean } {
  const name = { pageLink: "pageId", image: "alt" }[node.type.name];
  const value: unknown = name === undefined ? node.text : node.attrs[name];
  return { text: typeof value === "string" ? value : "", isAlt: node.type.name === "image" };
}

export function readView(doc: Node): View {
  const view = new Map<string, Sighting[]>();
  let block = "";
  let holder = 0;
  let at = 0;
  let isCode = false;
  doc.descendants((node) => {
    if (node.isBlock) {
      holder += 1;
      isCode = node.type.spec.code === true;
      const id = idOf(node);
      if (id !== null) block = originalId(id);
    }
    const { text, isAlt } = contentOf(node);
    const isLink = node.type.name === "pageLink";
    const isItalic = node.marks.some((mark) => mark.type.name === "italic");
    for (const [char] of text.matchAll(TRACKED)) {
      at += 1;
      view.set(char, [
        ...(view.get(char) ?? []),
        { block, holder, at, isItalic, isCode, isAlt, isLink },
      ]);
    }
  });
  return view;
}

/** The character's place, if it has exactly one. */
export function onlyPlace(view: View, char: string): Sighting | null {
  const [first, second] = view.get(char) ?? [];
  return first && !second ? first : null;
}

/** The character behind each one, if there is one in the same block. */
export function followers(view: View): Map<string, string> {
  const next = new Map<string, string>();
  const inOrder = [...view].flatMap(([char, places]) =>
    places.map((place) => ({ char, ...place })),
  );
  inOrder.sort((a, b) => a.at - b.at);
  for (const [index, { char, holder }] of inOrder.entries()) {
    const following = inOrder[index + 1];
    if (following?.holder === holder) next.set(char, following.char);
  }
  return next;
}
