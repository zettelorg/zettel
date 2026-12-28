import type { Node } from "@tiptap/pm/model";
import { type ReactNode, useEffect } from "react";

import type { PageId } from "@/api/types";
import { Button } from "@/ui";

import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import { type BlockViewProps, control } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import { canEdit } from "../steps";
import { focusCode, selectAllCode } from "./caret";
import type { CodeHeadProps } from "./CodeHead";
import type { LazyFormat } from "../format/lazy";
import type { Lazy } from "../lazy";
import { shownAs } from "../shown/kind";
import { type LazyShown, sharedShown } from "../shown/lazy";
import { openForCaret } from "../shown/source";
import { createStore, type Store, useStore } from "../store";

/** How far an arrow key scrolls code from the stop in front of it. */
const SCROLL_STEP = 40;

/** The keys that scroll code sideways from that stop, and how many steps each of them goes. */
const SCROLLS: Record<string, number> = {
  ArrowLeft: -1,
  ArrowRight: 1,
  Home: -Infinity,
  End: Infinity,
};

export const NO_HEAD = "The language and the button to copy could not be loaded";
export const NO_PICTURE = "What this shows could not be loaded";

const SCROLLED = "Code. The arrow keys scroll it.";
const ENTERED = "Code. The arrow keys scroll it, and Enter puts the caret in it.";

/**
 * A block of code: a head with its language, and the code itself, which never wraps and always
 * reads from the left, whatever the language of the page. For code that is shown as what it makes,
 * that stands in the head, and the code is there while it is open: for each person by themselves.
 */
class CodeBlockView extends ReactBlockView {
  override readonly contentDOM: HTMLElement;
  private readonly frame = document.createElement("div");
  private readonly isOpen: Store<boolean>;
  private readonly stop: () => void;

  constructor(props: BlockViewProps, portals: Portals, isOpen: Store<boolean>, Head: BlockPart) {
    super(props, portals, Head);
    const { frame } = this;
    frame.className = "blk-code";
    frame.dir = "ltr";
    const pre = document.createElement("pre");
    this.contentDOM = document.createElement("code");
    // Spelling marks under code are noise.
    this.contentDOM.spellcheck = false;
    pre.append(this.wayIn(pre), this.contentDOM);
    frame.append(this.mount, pre);
    this.dom.append(frame);
    this.isOpen = isOpen;
    this.stop = openForCaret(props.editor, props.getPos, isOpen);
    isOpen.subscribe(() => this.drawSource());
    this.drawSource();
  }

  protected override changed(before: Node): void {
    super.changed(before);
    this.drawSource();
  }

  private drawSource(): void {
    const isClosed = shownAs(this.node) !== null && !this.isOpen.get();
    this.frame.toggleAttribute("data-closed", isClosed);
  }

  override destroy(): void {
    this.stop();
    super.destroy();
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

interface LaterProps<Parts> {
  lazy: Lazy<Parts>;
  /** What is said when it could not be fetched. */
  lost: string;
  children: (parts: Parts) => ReactNode;
}

/**
 * The head of a code block, once what draws it has been fetched: it answers no key in the code.
 * Until then its room is kept, as high as the head will be, so that the code does not move when it
 * comes. If it could not be fetched, the room says so, with a way to try again.
 */
function Later<Parts>({ lazy, lost, children }: LaterProps<Parts>) {
  const fetched = useStore(lazy.state);
  useEffect(() => lazy.want(), [lazy]);
  if (fetched.is === "here") return children(fetched.parts);
  return (
    <div className="flex items-center gap-2 pt-1.5 pr-2 pl-2 font-sans text-xs text-ink-muted">
      <div className="h-control" aria-hidden="true" />
      {fetched.is === "failed" && (
        <>
          <span role="status" className="mr-auto">
            {lost}
          </span>
          <Button size="sm" variant="ghost" onClick={lazy.demand}>
            Try again
          </Button>
        </>
      )}
    </div>
  );
}

/** Each comes with a file of its own: the language with the bar for marked text, a picture by itself. */
export interface CodeParts {
  format: LazyFormat;
  shown?: LazyShown;
  /** The page that the code is on, or `null` in a document that is on no server. */
  page?: PageId | null;
}

/** Makes the element of a code block, whose head is drawn with the editor's other React parts. */
export const codeBlockView =
  (portals: Portals, { format, shown = sharedShown, page = null }: CodeParts): MakeBlockView =>
  (props) => {
    const { editor, getPos, node } = props;
    // Nothing is shown of no code, so it is there to be written.
    const isOpen = createStore(node.content.size === 0);
    const onSelect = () => selectAllCode(editor, getPos);
    const onCode = () => focusCode(editor, getPos);
    return new CodeBlockView(props, portals, isOpen, (part) => {
      const head: CodeHeadProps = { ...part, editor, onSelect, onCode };
      const kind = shownAs(part.node);
      return kind === null ? (
        <Later lazy={format} lost={NO_HEAD}>
          {({ CodeHead }) => <CodeHead {...head} />}
        </Later>
      ) : (
        <Later lazy={shown} lost={NO_PICTURE}>
          {({ Shown }) => <Shown {...head} kind={kind} isOpen={isOpen} page={page} />}
        </Later>
      );
    });
  };
