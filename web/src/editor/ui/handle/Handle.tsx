import type { Editor } from "@tiptap/core";
import { GripVertical, Plus } from "lucide-react";
import { useEffect, useRef, type CSSProperties } from "react";

import { cx, Icon, Menu, Tooltip } from "@/ui";

import { addBelow } from "./actions";
import { BlockMenuItems } from "./BlockMenu";
import { gripDrags, indentStep } from "./drag";
import { blockElement, type HandleState, type Held } from "./held";
import { useStore } from "../store";

/** As wide as the "+" and the grip together, with the gap to the text. */
const WIDTH = 46;
const NARROW_WIDTH = 24;

/** Beside the first line of the block: left of it, or right of a block that reads from the right. */
function placeOf(block: HTMLElement, isNarrow: boolean): CSSProperties {
  const box = block.getBoundingClientRect();
  const styles = getComputedStyle(block);
  const line = Number.parseFloat(styles.lineHeight) || 24;
  const top = box.top + Number.parseFloat(styles.paddingTop) + (line - 22) / 2;
  const reach = isNarrow ? NARROW_WIDTH : WIDTH;
  if (styles.direction === "rtl") return { top, left: box.right + 2 };
  return { top, left: box.left + Number.parseFloat(styles.paddingLeft) - reach };
}

const button =
  "relative grid h-[22px] w-5 place-items-center rounded-xs text-ink-faint after:absolute after:-inset-y-2 after:-inset-x-0.5 hover:bg-hover hover:text-ink focus-visible:bg-hover focus-visible:text-ink data-popup-open:bg-hover data-popup-open:text-ink";

interface GripProps {
  editor: Editor;
  held: Held;
  state: HandleState;
}

function Grip({ editor, held, state }: GripProps) {
  const grip = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(false);
  // The one button goes from block to block, and drags whichever it stands at when it is taken.
  useEffect(() => (grip.current ? gripDrags(grip.current, state) : undefined), [state]);
  const setMenu = (menu: boolean) => {
    state.held.set({ id: held.id, menu });
    // The menu gives the focus back to where it was taken from: the text.
    if (!menu) editor.view.focus();
  };
  return (
    <Menu
      open={held.menu}
      // A menu opens when its button is pressed. This button may be about to drag, so its menu
      // opens when it is let go again, and only closing is taken from the menu itself.
      onOpenChange={(menu) => {
        if (!menu) setMenu(false);
      }}
      side="bottom"
      align="start"
      trigger={
        <Tooltip content="Drag to move. Click for the menu." side="bottom">
          <button
            ref={grip}
            type="button"
            aria-label="Block actions"
            className={cx(button, "cursor-grab")}
            onPointerDown={() => {
              wasOpen.current = held.menu;
            }}
            onClick={() => {
              if (!wasOpen.current) setMenu(true);
              wasOpen.current = false;
            }}
          >
            <Icon icon={GripVertical} />
          </button>
        </Tooltip>
      }
    >
      <BlockMenuItems editor={editor} id={held.id} />
    </Menu>
  );
}

/** The line that shows where dragged blocks would land, moved in as far as their depth there. */
function DropLine({ editor, state }: { editor: Editor; state: HandleState }) {
  const place = useStore(state.drop);
  if (!place) return null;
  const page = editor.view.dom.getBoundingClientRect();
  const blocks = editor.view.dom.children;
  const below = blocks.item(place.before)?.getBoundingClientRect();
  const above = blocks.item(place.before - 1)?.getBoundingClientRect();
  const top = below && above ? (above.bottom + below.top) / 2 : (below?.top ?? above?.bottom ?? 0);
  const left = page.left + place.indent * indentStep(editor);
  return (
    <div
      aria-hidden="true"
      data-drop-line=""
      style={{ top: top - 1, left, width: Math.max(page.right - left, 0) }}
      className="pointer-events-none fixed z-(--layer-overlay) h-0.5 rounded-full bg-accent before:absolute before:-top-[3px] before:-left-1 before:size-2 before:rounded-full before:border-2 before:border-accent before:bg-canvas"
    />
  );
}

function useNarrow(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(width < 760px)").matches;
}

/**
 * The two buttons beside a block: "+" adds one below, the grip moves the block when it is dragged
 * and opens its menu when it is clicked. The same menu opens from the keyboard, with Ctrl or Cmd
 * and /. The handle knows its block by id, so it stands at the same block when others edit above.
 */
export function Handle({ editor, state }: { editor: Editor; state: HandleState }) {
  const held = useStore(state.held);
  const dragged = useStore(state.dragged);
  const isNarrow = useNarrow();
  // Read while drawing: the handle is drawn when the pointer moves, long after the page was laid out.
  const block = held ? blockElement(editor, held.id) : null;
  const place = block ? placeOf(block, isNarrow) : null;
  return (
    <>
      {held && place && (
        <div
          data-block-handle=""
          style={place}
          className={cx(
            "fixed z-(--layer-overlay) flex transition-opacity",
            dragged !== null && "opacity-0",
          )}
        >
          {!isNarrow && (
            <Tooltip content="Add a block below" side="bottom">
              <button
                type="button"
                aria-label="Add a block below"
                className={button}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => addBelow(editor, held.id)}
              >
                <Icon icon={Plus} />
              </button>
            </Tooltip>
          )}
          <Grip editor={editor} held={held} state={state} />
        </div>
      )}
      <DropLine editor={editor} state={state} />
    </>
  );
}
