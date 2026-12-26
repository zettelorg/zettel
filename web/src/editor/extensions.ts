import { type AnyExtension, type EditorOptions, Extension } from "@tiptap/core";
import { yCursorPlugin } from "@tiptap/y-tiptap";
import type { Awareness } from "y-protocols/awareness";

import { pageBodyOptions } from "./collab/body";
import type { Body } from "./session/document";
import { caretTone } from "./session/presence";
import { blockUi, type BlockUiOptions } from "./ui";

/** A caret is drawn in one of the eight colours of the people on a page, by this class. */
const colorClass = (user: unknown): string => `caret-${caretTone(user)}`;

/**
 * Somebody else's caret: a thin line in their colour, and their name above it. The name is there for
 * whoever looks at the text. A screen reader hears who is on the page from the head of the page, and
 * would otherwise read a name in the middle of every sentence somebody else is in.
 */
function caret(user: { name: string }): HTMLElement {
  const line = document.createElement("span");
  line.className = `caret ${colorClass(user)}`;
  line.setAttribute("aria-hidden", "true");
  // The label follows the direction of the text it stands in, and opens away from the caret. The
  // name inside keeps its own direction.
  const name = document.createElement("span");
  name.className = "caret-name";
  const written = document.createElement("bdi");
  written.textContent = user.name;
  name.append(written);
  // Without these the browser may break the line at the caret, as y-tiptap's own caret notes.
  line.append("\u2060", name, "\u2060");
  return line;
}

/** Where the others are in the text. */
const Carets = Extension.create<{ awareness: Awareness | null }>({
  name: "carets",
  addOptions: () => ({ awareness: null }),
  addProseMirrorPlugins() {
    const { awareness } = this.options;
    if (awareness === null) return [];
    return [
      yCursorPlugin(awareness, {
        cursorBuilder: caret,
        selectionBuilder: (user) => ({ class: `caret-range ${colorClass(user)}` }),
      }),
    ];
  },
});

/** The carets of the others on the page of `body`, and where this page view's own is, for them. */
export const carets = (body: Body): AnyExtension =>
  Carets.configure({ awareness: body.presence.awareness });

/** Everything the editor of a page is made of: its document, what is drawn around the blocks, carets. */
export function pageExtensions(body: Body, around: BlockUiOptions): AnyExtension[] {
  return [...body.extensions, ...blockUi(around), carets(body)];
}

/** Options the editor of a page needs. */
export const pageEditorOptions = {
  ...pageBodyOptions,
  /** Markdown is pasted as text. Tiptap's marks would turn pasted `**bold**` into bold. */
  enablePasteRules: false,
} as const satisfies Partial<EditorOptions>;
