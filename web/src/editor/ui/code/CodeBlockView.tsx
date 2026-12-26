import { useEffect } from "react";

import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import { type BlockViewProps, control } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import { canEdit } from "../steps";
import { focusCode, selectAllCode } from "./caret";
import type { CodeHeadProps } from "./CodeHead";
import type { LazyFormat } from "../format/lazy";
import { useStore } from "../store";

/** How far an arrow key scrolls code from the stop in front of it. */
const SCROLL_STEP = 40;

/** The keys that scroll code sideways from that stop, and how many steps each of them goes. */
const SCROLLS: Record<string, number> = {
  ArrowLeft: -1,
  ArrowRight: 1,
  Home: -Infinity,
  End: Infinity,
};

const SCROLLED = "Code. The arrow keys scroll it.";
const ENTERED = "Code. The arrow keys scroll it, and Enter puts the caret in it.";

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
    pre.append(this.wayIn(pre), this.contentDOM);
    frame.append(this.mount, pre);
    this.dom.append(frame);
  }

  /**
   * Long lines scroll sideways, and what scrolls has to be reached by the Tab key. The code itself
   * cannot be the stop: a click on it would give the focus to that stop and not to the text, which
   * then would not know it is typed in. So a stop of its own stands in front of the code. From it
   * the arrow keys scroll the code, and Enter goes into the code where that can be changed. It keeps
   * the focus until then, so that Shift and Tab go on to the head of the block.
   */
  private wayIn(pre: HTMLElement): HTMLElement {
    const stop = control("button", "blk-code-keys");
    stop.tabIndex = 0;
    const name = () => stop.setAttribute("aria-label", canEdit(this.editor) ? ENTERED : SCROLLED);
    name();
    // A page says that it may no longer be changed without telling its blocks.
    stop.addEventListener("focus", name);
    stop.addEventListener("click", () => {
      if (canEdit(this.editor)) focusCode(this.editor, this.getPos);
    });
    stop.addEventListener("keydown", (event) => {
      const steps = SCROLLS[event.key];
      if (steps === undefined) return;
      event.preventDefault();
      const wanted = pre.scrollLeft + steps * SCROLL_STEP;
      pre.scrollLeft = Math.max(0, Math.min(wanted, pre.scrollWidth));
    });
    return stop;
  }
}

/**
 * The head of a code block, once what draws it has been fetched: it comes with the bar for marked
 * text, since it answers no key in the code. Until then its room is kept, so that the code does not
 * move when it comes.
 */
function Head({ lazy, ...head }: CodeHeadProps & { lazy: LazyFormat }) {
  const fetched = useStore(lazy.state);
  useEffect(() => lazy.want(), [lazy]);
  if (fetched.is !== "here") return <div aria-hidden="true" className="h-control pt-1.5" />;
  const { CodeHead } = fetched.parts;
  return <CodeHead {...head} />;
}

/** Makes the element of a code block, whose head is drawn with the editor's other React parts. */
export const codeBlockView =
  (portals: Portals, lazy: LazyFormat): MakeBlockView =>
  (props) => {
    const onSelect = () => selectAllCode(props.editor, props.getPos);
    const onCode = () => focusCode(props.editor, props.getPos);
    return new CodeBlockView(props, portals, (part) => (
      <Head {...part} lazy={lazy} editor={props.editor} onSelect={onSelect} onCode={onCode} />
    ));
  };
