import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { Command } from "@tiptap/pm/state";

import { idOf, readBlocks, subtreeEnd } from "../flat/model";
import { linkKept } from "../ui/format/marks";
import { onBlock, type Reach } from "../ui/handle/actions";
import { keep, type Kept } from "../ui/kept";
import { idAt, type StepName } from "../ui/steps";
import { type Client, wholePosition } from "./client";
import { TRACKED } from "./trace";

/** The text a link is being written for, and every letter of the page that was not in it. */
interface HeldText {
  kept: Kept;
  outside: ReadonlySet<string>;
  href: string;
}

/**
 * What somebody has open while the others go on: the menu of a block, the field of a link. The
 * command comes later, and may only touch what it was opened for.
 */
interface Held {
  block: string | null;
  text: HeldText | null;
  links: number;
}

const held = new WeakMap<Client, Held>();

const heldBy = (client: Client): Held => held.get(client) ?? { block: null, text: null, links: 0 };

/** Opens the menu of the block with the caret, as the handle does: it remembers which block it is. */
export function openMenu(client: Client): void {
  const { state } = client.editor;
  const block = idAt(client.editor, state.selection.$from.index(0));
  held.set(client, { ...heldBy(client), block });
}

/** What a block is, apart from where it stands: enough to see that a command left it alone. */
function portrait(node: Node): string {
  const { indent: _indent, ...attrs }: Record<string, unknown> = node.attrs;
  return `${node.type.name} ${JSON.stringify(attrs)} ${node.textContent}`;
}

const portraits = ({ state }: Editor): Map<string, string> =>
  new Map(state.doc.children.map((node) => [idOf(node) ?? "", portrait(node)]));

/** The block and the blocks below it, which a command for the block may take along. */
function family({ state }: Editor, id: string): ReadonlySet<string> {
  const blocks = readBlocks(state.doc);
  const index = blocks.findIndex(({ node }) => idOf(node) === id);
  if (index === -1) return new Set();
  const ids = blocks.slice(index, subtreeEnd(blocks, index)).map(({ node }) => idOf(node) ?? "");
  return new Set(ids);
}

/**
 * Chooses an entry of the menu that was opened earlier. Whatever the others did meanwhile, no block
 * but the one the menu was for, and those below it where the command takes them along, may be gone
 * or another one afterwards.
 */
export function chooseFromMenu(
  client: Client,
  name: string,
  step: StepName,
  command: Command,
  reach: Reach = "family",
): void {
  const { editor } = client;
  const { block } = heldBy(client);
  if (block === null) return;
  held.set(client, { ...heldBy(client), block: null });
  const before = portraits(editor);
  const meant = reach === "alone" ? new Set([block]) : family(editor, block);
  onBlock(editor, block, step, command, reach);
  const after = portraits(editor);
  for (const [id, was] of before) {
    if (meant.has(id) || after.get(id) === was) continue;
    const what = after.has(id) ? "changed" : "removed";
    throw new Error(`${name} for block ${block} ${what} block ${id}`);
  }
}

const lettersIn = (text: string): string[] => text.match(TRACKED) ?? [];

/** Marks a few letters behind the caret and opens the field of a link for them. */
export function openLinkField(client: Client, extra: number): void {
  const { state } = client.editor;
  const { $from } = state.selection;
  const { parent } = $from;
  if (!parent.isTextblock || parent.type.spec.code) return;
  const from = $from.pos;
  const to = wholePosition(state.doc, Math.min(from + 1 + Math.floor(extra * 5), $from.end()));
  const kept = from < to ? keep(state, { from, to }) : null;
  if (!kept) return;
  const inside = new Set(lettersIn(state.doc.textBetween(from, to)));
  const outside = new Set(lettersIn(state.doc.textContent).filter((char) => !inside.has(char)));
  const { links, block } = heldBy(client);
  const href = `https://example.org/held/${client.index}-${links}`;
  held.set(client, { block, links: links + 1, text: { kept, outside, href } });
}

/** The letters that are a link to that address. */
function linkedTo({ state }: Editor, href: string): string[] {
  const linked: string[] = [];
  state.doc.descendants((node) => {
    const isLinked = node.marks.some((mark) => mark.attrs["href"] === href);
    if (isLinked) linked.push(...lettersIn(node.text ?? ""));
  });
  return linked;
}

/**
 * Applies the link that was opened earlier. No letter that stood outside the marked text then may be
 * part of the link now, however the text has moved.
 */
export function applyLinkField(client: Client): void {
  const { text } = heldBy(client);
  if (!text) return;
  held.set(client, { ...heldBy(client), text: null });
  linkKept(client.editor, text.kept, text.href);
  const wrong = linkedTo(client.editor, text.href).filter((char) => text.outside.has(char));
  if (wrong.length > 0)
    throw new Error(`the link field linked ${wrong.join("")}, which was not marked`);
}
