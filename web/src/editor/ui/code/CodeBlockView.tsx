import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";

import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import type { BlockViewProps } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import { CodeHead } from "./CodeHead";

/**
 * A block of code: a head with its language, and the code itself, which never wraps and always
 * reads from the left, whatever the language of the page.
 */
class CodeBlockView extends ReactBlockView {
  override readonly contentDOM: HTMLElement;

  constructor(props: BlockViewProps, portals: Portals, Head: BlockPart) {
    super(props, portals, Head);
    const frame = document.createElement("div");
    frame.className = "blk-code";
    frame.dir = "ltr";
    const pre = document.createElement("pre");
    this.contentDOM = document.createElement("code");
    // Spelling marks under code are noise.
    this.contentDOM.spellcheck = false;
    pre.append(this.contentDOM);
    frame.append(this.mount, pre);
    this.dom.append(frame);
  }
}

/** Selects all the code of the block at that place, with the focus in the text. */
function selectAll(editor: Editor, getPos: () => number | undefined): void {
  const pos = getPos();
  const node = pos === undefined ? null : editor.state.doc.nodeAt(pos);
  if (pos === undefined || !node) return;
  const { state, view } = editor;
  const all = TextSelection.create(state.doc, pos + 1, pos + 1 + node.content.size);
  view.dispatch(state.tr.setSelection(all));
  view.focus();
}

/** Makes the element of a code block, whose head is drawn with the editor's other React parts. */
export const codeBlockView =
  (portals: Portals): MakeBlockView =>
  (props) => {
    const onSelect = () => selectAll(props.editor, props.getPos);
    return new CodeBlockView(props, portals, (part) => (
      <CodeHead {...part} editor={props.editor} onSelect={onSelect} />
    ));
  };
