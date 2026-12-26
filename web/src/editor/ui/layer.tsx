import { type Editor, Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import type { ReactNode } from "react";
import { createRoot } from "react-dom/client";

import { TooltipProvider } from "@/ui";

/** Something drawn over the page for its blocks: a menu, a bar, a handle. */
export interface LayerPart {
  name: string;
  Part: (props: { editor: Editor }) => ReactNode;
}

/** Where a test finds what the editor draws outside its text. */
export const LAYER_NAME = "data-editor-layer";

/**
 * Beside the text, so that a bar over it belongs to the same part of the page as the text itself for
 * whoever moves through the page by its landmarks. Everything in it has a fixed place on the screen,
 * so no element around the text may be transformed.
 */
function mount(editor: Editor, parts: readonly LayerPart[]) {
  const host = document.createElement("div");
  host.setAttribute(LAYER_NAME, "");
  (editor.view.dom.parentElement ?? document.body).append(host);
  const root = createRoot(host);
  root.render(
    <TooltipProvider>
      {parts.map(({ name, Part }) => (
        <Part key={name} editor={editor} />
      ))}
    </TooltipProvider>,
  );
  return {
    destroy: () => {
      host.remove();
      // The editor can go while React draws the page around it, and React refuses to end a root then.
      queueMicrotask(() => root.unmount());
    },
  };
}

/**
 * One React root for everything the editor draws around its text. The parts follow the editor's
 * state themselves, so a key press that concerns none of them draws nothing.
 */
export const Layer = Extension.create<{ parts: readonly LayerPart[] }>({
  name: "blockLayer",
  addOptions: () => ({ parts: [] }),
  addProseMirrorPlugins() {
    const { editor, options } = this;
    return [new Plugin({ view: () => mount(editor, options.parts) })];
  },
});
