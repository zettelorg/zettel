import { type AnyExtension, type EditorOptions, Extension } from "@tiptap/core";
import { yCursorPlugin } from "@tiptap/y-tiptap";
import type { Awareness } from "y-protocols/awareness";

import { pageBodyOptions } from "./collab/body";
import { Outline } from "./flat/outlinePlugin";
import type { Body } from "./session/document";
import { caretTone } from "./session/presence";
import { blockUi, type BlockUiOptions } from "./ui";

/** A caret is drawn in one of the eight colours of the people on a page, by this class. */
const colorClass = (user: unknown): string => `caret-${caretTone(user)}`;

/**
 * Somebody else's caret: a thin line in their colour, and their name above it. Both are drawn by the
 * stylesheet, the name from an attribute: the element itself holds no text and takes no room, so the
 * words of the line read, copy and join their letters as if nobody were there. The name is for
 * whoever looks at the text. A screen reader hears who is on the page from the head of the page.
 */
function caret(user: { name: string }): HTMLElement {
  const line = document.createElement("span");
  line.className = `caret ${colorClass(user)}`;
  line.setAttribute("aria-hidden", "true");
  const name = document.createElement("span");
  name.className = "caret-name";
  name.dataset["name"] = user.name;
  line.append(name);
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
  const { folds = null } = around;
  const own = body.extensions.map((one) =>
    one.name === Outline.name ? Outline.configure({ folds }) : one,
  );
  return [...own, ...blockUi(around), carets(body)];
}

/** Options the editor of a page needs. */
export const pageEditorOptions = {
  ...pageBodyOptions,
  /** Markdown is pasted as text. Tiptap's marks would turn pasted `**bold**` into bold. */
  enablePasteRules: false,
} as const satisfies Partial<EditorOptions>;
