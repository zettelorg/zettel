import { DOMSerializer, Fragment, type Node, type Schema } from "@tiptap/pm/model";

import { createRandomId, type CreateId } from "./ids";

/** The mark of a comment thread, and the node of a mention, as the schema calls them. */
const COMMENT = "comment";
const MENTION = "mention";

function copyOf(node: Node, createId: CreateId): Node {
  const marks = node.marks.filter((mark) => mark.type.name !== COMMENT);
  if (node.isText) return node.mark(marks);
  if (node.type.name === MENTION) {
    return node.type.create({ ...node.attrs, id: createId() }, null, marks);
  }
  return node.copy(asCopy(node.content, createId)).mark(marks);
}

/**
 * The same content as a second piece of it, beside one that stays. A comment is about the words it
 * was made on, so the copy has none of its marks, and a mention tells somebody once, so each one in
 * the copy is a new mention with an id of its own. Whatever makes two of one goes through here:
 * "Duplicate", and all that is pasted or dropped. What is only moved keeps both.
 */
export function asCopy(content: Fragment, createId: CreateId = createRandomId): Fragment {
  // It joins the pieces of text that only a comment held apart.
  return Fragment.fromArray(content.content.map((node) => copyOf(node, createId)));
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
