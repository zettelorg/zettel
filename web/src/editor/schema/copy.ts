import { DOMSerializer, Fragment, type Node, type Schema } from "@tiptap/pm/model";

import type { BlockId } from "@/api/types";

import { createRandomId, type CreateId, readId } from "./ids";

/** The mark of a comment thread, and the node of a mention, as the schema calls them. */
const COMMENT = "comment";
const MENTION = "mention";

/** What a mention is called in the copy. */
type Rename = (node: Node) => BlockId;

function renamed(content: Fragment, rename: Rename): Fragment {
  const copyOf = (node: Node): Node => {
    const marks = node.marks.filter((mark) => mark.type.name !== COMMENT);
    if (node.isText) return node.mark(marks);
    if (node.type.name === MENTION) {
      return node.type.create({ ...node.attrs, id: rename(node) }, null, marks);
    }
    return node.copy(renamed(node.content, rename)).mark(marks);
  };
  // It joins the pieces of text that only a comment held apart.
  return Fragment.fromArray(content.content.map(copyOf));
}

/**
 * The same content as a second piece of it, beside one that stays. A comment is about the words it
 * was made on, so the copy has none of its marks, and a mention tells somebody once, so each one in
 * the copy is a new mention with an id of its own. Whatever makes two of one goes through here, as
 * "Duplicate" does. What is only moved keeps both.
 */
export const asCopy = (content: Fragment, createId: CreateId = createRandomId): Fragment =>
  renamed(content, () => createId());

/**
 * What is pasted or dropped on a page with this text. It is a copy too, but nobody knows whether what
 * it was copied from is still there: words that were cut are put down somewhere else. So a mention
 * is the one that it was if the page does not have that one any more, and the first with its id.
 */
export function asArrived(
  content: Fragment,
  page: Node,
  createId: CreateId = createRandomId,
): Fragment {
  const taken = new Set<BlockId>();
  page.descendants((node) => {
    const id = node.type.name === MENTION ? readId(node.attrs["id"]) : null;
    if (id !== null) taken.add(id);
  });
  return renamed(content, ({ attrs }) => {
    const was = readId(attrs["id"]);
    const id = was === null || taken.has(was) ? createId() : was;
    taken.add(id);
    return id;
  });
}

/**
 * How the marks of copied text are written for the clipboard: as the schema writes them, and the mark
 * of a comment not at all. Another program gets the words, and neither which of them somebody
 * commented on nor the id of the thread, which says when it began.
 */
export function marksOfCopy(schema: Schema): ReturnType<typeof DOMSerializer.marksFromSchema> {
  const written = Object.entries(DOMSerializer.marksFromSchema(schema));
  return Object.fromEntries(written.filter(([name]) => name !== COMMENT));
}
