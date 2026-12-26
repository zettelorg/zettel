// A browser without the browser: a Yjs document that y-tiptap changes the way its plugin does.
import { initProseMirrorDoc, updateYFragment } from "@tiptap/y-tiptap";
import { Transform } from "prosemirror-transform";
import * as Y from "yjs";
import { TEXT_HOLDERS, schema } from "./schema.mjs";

function fillTextHolders(parent) {
  if (TEXT_HOLDERS.has(parent.nodeName)) {
    if (parent.length === 0) parent.insert(0, [new Y.XmlText()]);
    return;
  }
  for (const child of parent.toArray()) {
    if (child instanceof Y.XmlElement) fillTextHolders(child);
  }
}

export class Client {
  constructor(id) {
    this.doc = new Y.Doc();
    this.doc.clientID = id;
    this.root = this.doc.getXmlFragment("default");
    this.sent = [];
    this.doc.on("update", (update, origin) => {
      if (origin !== "network") this.sent.push(update);
    });
  }

  /** The document as the editor shows it. */
  get content() {
    return initProseMirrorDoc(this.root, schema).doc;
  }

  /** Changes the content through ProseMirror and lets y-tiptap write the difference. */
  edit(change) {
    const { doc, meta } = initProseMirrorDoc(this.root, schema);
    const transform = new Transform(doc);
    change(transform);
    this.doc.transact(() => {
      updateYFragment(this.doc, this.root, transform.doc, meta);
      fillTextHolders(this.root);
    });
  }

  receive(update) {
    Y.applyUpdate(this.doc, update, "network");
  }

  /** The updates made since the last call. */
  take() {
    return this.sent.splice(0);
  }
}

const isText = (type) => type instanceof Y.XmlText;

function appendRuns(runs, text) {
  for (const { insert, attributes } of text.toDelta()) {
    const marks = attributes ?? {};
    const last = runs.at(-1);
    if (last && canonical(last[1]) === canonical(marks)) last[0] += insert;
    else runs.push([insert, marks]);
  }
}

/** JSON with the keys in order, so that equal values are equal strings. */
export const canonical = (value) =>
  JSON.stringify(value, (_, inner) =>
    inner && typeof inner === "object" && !Array.isArray(inner)
      ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => (a < b ? -1 : 1)))
      : inner,
  );

/** What the engine's tree has to be: `{ n: name, a: attributes, c: children }` or `{ t: runs }`. */
export function treeOf(parent) {
  const nodes = [];
  for (const child of parent.toArray()) {
    if (isText(child)) {
      if (!nodes.at(-1)?.t) nodes.push({ t: [] });
      appendRuns(nodes.at(-1).t, child);
    } else {
      nodes.push({ n: child.nodeName, a: child.getAttributes(), c: treeOf(child) });
    }
  }
  return nodes;
}
