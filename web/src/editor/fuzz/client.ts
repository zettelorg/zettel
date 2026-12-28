import { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { type Command, TextSelection } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import { vi } from "vitest";
import * as Y from "yjs";

import { openBody, pageBodyOptions } from "../collab/body";
import { charactersOf } from "../collab/characters";
import type { CompositionGate } from "../collab/composition";
import type { MergeGuard } from "../collab/mergeGuard";
import { madeId } from "../schema/ids";
import { LoopLimit } from "./limits";

/**
 * A part of the editor that exists because of one way to lose text or a page. Tests leave it out to
 * show that way, so nobody can take the part out unnoticed.
 */
export type Part =
  | "blockIdentity"
  | "caretKeeper"
  | "contentCheck"
  | "inlineIdentity"
  | "keymapOff"
  | "mergeGuard"
  | "noAutomaticTableRepair"
  | "textSlots"
  | "undoRescue"
  | "wholeCaret"
  | "wholeCharacters";

export interface ClientOptions {
  index?: number;
  clientId?: number;
  without?: readonly Part[];
}

export const REMOTE = { name: "remote" };

/** Somebody with a page open. */
export class Client {
  readonly index: number;
  readonly contentErrors: string[] = [];
  doc: Y.Doc;
  editor: Editor;
  guard: MergeGuard;
  gate: CompositionGate;
  private readonly without: ReadonlySet<string>;
  private readonly openers: ((doc: Y.Doc) => void)[] = [];
  private created = 0;

  constructor(page: Uint8Array, { index = 0, clientId = 100, without = [] }: ClientOptions = {}) {
    this.index = index;
    this.without = new Set(without);
    const opened = this.open(page, clientId);
    ({ doc: this.doc, editor: this.editor, guard: this.guard, gate: this.gate } = opened);
  }

  private open(page: Uint8Array, clientId: number) {
    const doc = new Y.Doc();
    doc.clientID = clientId;
    Y.applyUpdate(doc, page);
    const { guard, gate, extensions } = openBody(doc, () =>
      madeId(`c${this.index}-${this.created++}`),
    );
    const left = this.without;
    const editor = new Editor({
      element: document.createElement("div"),
      enableCoreExtensions: left.has("keymapOff") || pageBodyOptions.enableCoreExtensions,
      enableContentCheck: !left.has("contentCheck"),
      onContentError: ({ error }) => this.contentErrors.push(error.message),
      extensions: [...extensions.filter(({ name }) => !left.has(name)), LoopLimit],
    });
    // However slow the machine is: `stopCapturing` says when an entry ends.
    undoManagerOf({ editor }).captureTimeout = Infinity;
    return { doc, editor, guard, gate };
  }

  /** Calls back with the document, and with the next one when the page is loaded again. */
  onOpen(opened: (doc: Y.Doc) => void): void {
    this.openers.push(opened);
    opened(this.doc);
  }

  /** Loads the page again: another client id, no undo, and no former text that counts as own. */
  reload(clientId: number): void {
    const page = Y.encodeStateAsUpdate(this.doc);
    this.close();
    Object.assign(this, this.open(page, clientId));
    for (const opened of this.openers) opened(this.doc);
  }

  /** Applies what others sent. */
  receive(updates: readonly Uint8Array[]): void {
    if (!this.without.has("mergeGuard")) this.guard.applyBatch(updates, REMOTE);
    else for (const update of updates) Y.applyUpdate(this.doc, update, REMOTE);
  }

  close(): void {
    this.editor.destroy();
    this.doc.destroy();
  }
}

/** Calls back with every change this client made itself, repairs included. */
export function onLocalUpdate(client: Client, send: (update: Uint8Array) => void): void {
  client.onOpen((opened) => {
    opened.on("update", (bytes: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
      if (tr.local) send(bytes);
    });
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

export function undoManagerOf({ editor }: Pick<Client, "editor">): Y.UndoManager {
  const manager: unknown = yUndoPluginKey.getState(editor.state)?.undoManager;
  if (!(manager instanceof Y.UndoManager)) throw new Error("There is no undo manager");
  return manager;
}

/** What comes next is undone on its own. */
export function stopCapturing(client: Client): void {
  undoManagerOf(client).stopCapturing();
}

/** The position, or the one before the character that it is in the middle of. No caret can be there. */
export function wholePosition(doc: Node, pos: number): number {
  const { parent, parentOffset } = doc.resolve(pos);
  let end = 0;
  const units = parent.textBetween(0, parent.content.size, null, "\ufffc").split("");
  for (const character of charactersOf(units)) {
    if (end + character.length > parentOffset) break;
    end += character.length;
  }
  return parent.isTextblock ? pos - parentOffset + end : pos;
}
