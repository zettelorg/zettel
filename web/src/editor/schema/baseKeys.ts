import { Extension } from "@tiptap/core";
import { baseKeymap } from "@tiptap/pm/commands";
import { keymap } from "@tiptap/pm/keymap";

/** ProseMirror's own keys, for what no other extension handles. They come last. */
export const BaseKeys = Extension.create({
  name: "baseKeys",
  priority: 10,
  addProseMirrorPlugins: () => [keymap(baseKeymap)],
});
