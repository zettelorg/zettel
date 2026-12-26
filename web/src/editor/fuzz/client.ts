import { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type Command, TextSelection } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import { vi } from "vitest";
import * as Y from "yjs";

import { bodyOf, pageBody, pageBodyOptions } from "../collab/body";
import { MergeGuard } from "../collab/mergeGuard";
import { LoopLimit } from "./limits";

/**
 * A part of the editor that exists because of one way to lose text or a page. Tests leave it out to
 * show that way, so nobody can take the part out unnoticed.
 */
export type Part =
  | "blockIdentity"
  | "contentCheck"
  | "inlineIdentity"
  | "keymapOff"
  | "mergeGuard"
  | "noAutomaticTableRepair"
  | "textSlots"
  | "undoRescue";

export interface ClientOptions {
  index?: number;
  clientId?: number;
  without?: readonly Part[];
}

export interface Client {
  index: number;
  doc: Y.Doc;
  editor: Editor;
  /** Applies what another client sent. */
  receive: (updates: readonly Uint8Array[]) => void;
  guard: MergeGuard;
  contentErrors: string[];
}

export const REMOTE = { name: "remote" };

export function createClient(
  page: Uint8Array,
  { index = 0, clientId = 100, without = [] }: ClientOptions = {},
): Client {
  const doc = new Y.Doc();
  doc.clientID = clientId;
  Y.applyUpdate(doc, page);
  let created = 0;
  const createId = () => `c${index}-${created++}`;
  const contentErrors: string[] = [];
  const left = new Set<string>(without);
  const guard = new MergeGuard(bodyOf(doc), { createId });
  const editor = new Editor({
    element: document.createElement("div"),
    enableCoreExtensions: left.has("keymapOff") || pageBodyOptions.enableCoreExtensions,
    enableContentCheck: !left.has("contentCheck"),
    onContentError: ({ error }) => contentErrors.push(error.message),
    extensions: [
      ...pageBody(doc, guard, createId).filter(({ name }) => !left.has(name)),
      LoopLimit,
    ],
  });
  const receive = (updates: readonly Uint8Array[]) => {
    if (!left.has("mergeGuard")) guard.applyBatch(updates, REMOTE);
    else for (const update of updates) Y.applyUpdate(doc, update, REMOTE);
  };
  return { index, doc, editor, receive, guard, contentErrors };
}

export function destroyClient({ editor, doc }: Client): void {
  editor.destroy();
  doc.destroy();
}

/** Calls back with every change this client made itself, repairs included. */
export function onLocalUpdate({ doc }: Client, send: (update: Uint8Array) => void): void {
  doc.on("update", (bytes: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
    if (tr.local) send(bytes);
  });
}

/** jsdom has no ClipboardEvent. ProseMirror only passes it on to the handlers. */
export function pasteHtml({ editor }: Pick<Client, "editor">, html: string): void {
  vi.stubGlobal("ClipboardEvent", Event);
  editor.view.pasteHTML(html);
}

export function pasteText({ editor }: Pick<Client, "editor">, text: string): void {
  vi.stubGlobal("ClipboardEvent", Event);
  editor.view.pasteText(text);
}

export const run = ({ editor }: Client, command: Command): boolean =>
  command(editor.state, (tr) => editor.view.dispatch(tr), editor.view);

export interface Line {
  /** The position of its first character. */
  start: number;
  size: number;
}

/** Everything the caret can be in: blocks with text, and table cells. */
export function linesOf(doc: Node): Line[] {
  const lines: Line[] = [];
  doc.descendants((node, pos) => {
    if (!node.isTextblock) return true;
    lines.push({ start: pos + 1, size: node.content.size });
    return false;
  });
  return lines;
}

/** Selects from one offset in a line to another one, by default in the same place. */
export function select(
  client: Pick<Client, "editor">,
  line: number,
  from: number,
  to = from,
): void {
  const { doc, tr } = client.editor.state;
  const target = linesOf(doc)[line];
  if (!target) throw new Error(`There is no line ${line}`);
  const selection = TextSelection.create(doc, target.start + from, target.start + to);
  client.editor.view.dispatch(tr.setSelection(selection));
}

export function type(client: Client, line: number, offset: number, text: string): void {
  select(client, line, offset);
  client.editor.view.dispatch(client.editor.state.tr.insertText(text));
}

/** What comes next is undone on its own. */
export function stopCapturing({ editor }: Client): void {
  yUndoPluginKey.getState(editor.state)?.undoManager.stopCapturing();
}
