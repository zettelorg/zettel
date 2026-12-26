import { type Editor, Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import type { NodeViewConstructor } from "@tiptap/pm/view";

import { TextBlockView } from "./textBlockView";
import { BlockView, type BlockViewProps } from "./view";

/** A block that draws nothing but itself: a divider. */
class PlainBlockView extends BlockView {}

export type MakeBlockView = (props: BlockViewProps) => BlockView;

const viewOf =
  (editor: Editor, make: MakeBlockView): NodeViewConstructor =>
  (node, _view, getPos) =>
    make({ node, editor, getPos });

const OWN: Record<string, MakeBlockView> = {
  textBlock: (props) => new TextBlockView(props),
  divider: (props) => new PlainBlockView(props),
};

/** The elements of the blocks. `more` are those of blocks that need more than this folder has. */
export const BlockViews = Extension.create<{ more: Record<string, MakeBlockView> }>({
  name: "blockViews",
  addOptions: () => ({ more: {} }),
  addProseMirrorPlugins() {
    const { editor, options } = this;
    const makers = Object.entries({ ...OWN, ...options.more });
    return [
      new Plugin({
        props: {
          nodeViews: Object.fromEntries(makers.map(([name, make]) => [name, viewOf(editor, make)])),
          attributes: { "aria-label": "Page text", "aria-multiline": "true" },
        },
      }),
    ];
  },
});
