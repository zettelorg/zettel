import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { type FlatBlock, readBlocks } from "../../flat/model";
import { causedByYjs } from "../../schema/origin";

/** A callout or a quote that the blocks below it stand in. */
interface Frame {
  kind: "callout" | "quote";
  color: string | null;
  indent: number;
  /** The block itself, and the last block inside it so far. */
  index: number;
  last: number;
}

function frameOf({ node, indent, index }: FlatBlock): Frame | null {
  const kind: unknown = node.attrs["kind"];
  if (node.type.name !== "textBlock" || (kind !== "callout" && kind !== "quote")) return null;
  const color: unknown = node.attrs["color"];
  return { kind, color: typeof color === "string" ? color : null, indent, index, last: index };
}

type Look = Record<string, string>;

/**
 * What each block is drawn with because of the frame it is in. The page is a flat list, so a callout
 * cannot hold its children: each of them draws its own part of the box, and has to be told.
 */
export function readFrames(doc: Node): Map<number, Look> {
  const looks = new Map<number, Look>();
  const open: Frame[] = [];
  const close = (frame: Frame) => {
    if (frame.last === frame.index) return;
    looks.set(frame.index, { ...looks.get(frame.index), "data-frame-open": "" });
    looks.set(frame.last, { ...looks.get(frame.last), "data-frame-end": "" });
  };
  for (const block of readBlocks(doc)) {
    while ((open.at(-1)?.indent ?? -1) >= block.indent) close(open.pop() ?? { ...NO_FRAME });
    const around = open.at(-1);
    if (around) {
      for (const frame of open) frame.last = block.index;
      looks.set(block.index, {
        "data-frame": around.kind,
        ...(around.color !== null && { "data-frame-color": around.color }),
        style: `--frame-indent: ${around.indent}`,
      });
    }
    const frame = frameOf(block);
    if (frame) open.push(frame);
  }
  for (const frame of open) close(frame);
  return looks;
}

const NO_FRAME: Frame = { kind: "quote", color: null, indent: -1, index: -1, last: -1 };

function build(doc: Node): DecorationSet {
  const looks = readFrames(doc);
  if (looks.size === 0) return DecorationSet.empty;
  const decorations: Decoration[] = [];
  doc.forEach((node, pos, index) => {
    const look = looks.get(index);
    if (look) decorations.push(Decoration.node(pos, pos + node.nodeSize, look));
  });
  return DecorationSet.create(doc, decorations);
}

/** Typing replaces one block with one that looks the same, which changes no frame. */
export const hasSameShape = (before: Node, after: Node): boolean =>
  before.childCount === after.childCount &&
  after.children.every((next, index) => {
    const old = before.child(index);
    return old === next || old.hasMarkup(next.type, next.attrs, next.marks);
  });

function apply(tr: Transaction, value: DecorationSet): DecorationSet {
  if (!tr.docChanged) return value;
  // What others write arrives as new blocks, which have lost what the old ones were drawn with.
  const isKept = !causedByYjs([tr]) && hasSameShape(tr.before, tr.doc);
  return isKept ? value.map(tr.mapping, tr.doc) : build(tr.doc);
}

const key = new PluginKey<DecorationSet>("frames");

/** Draws quotes and callouts across the blocks below them. */
export const Frames = Extension.create({
  name: "frames",
  addProseMirrorPlugins: () => [
    new Plugin<DecorationSet>({
      key,
      state: { init: (_, { doc }) => build(doc), apply },
      props: { decorations: (state) => key.getState(state) },
    }),
  ],
});
