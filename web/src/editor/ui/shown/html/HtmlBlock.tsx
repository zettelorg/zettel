import { AppWindow, CirclePause, Code, MoveVertical, RotateCw } from "lucide-react";
import { type CSSProperties, useEffect, useRef } from "react";

import { MenuItem } from "@/ui";

import { idOf } from "../../../flat/model";
import { HTML_HEIGHT } from "../../../schema/codeBlock";
import { useCanEdit } from "../../useCanEdit";
import type { ShownProps } from "../Shown";
import { backToText, showAsCode, ShownHead } from "../ShownHead";
import { useSettled } from "../useSettled";
import { Note, Question, WHY } from "./Asks";
import { askBrowser } from "./holding";
import { useFrame } from "./useFrame";
import { useHeight } from "./useHeight";

/** How long nobody types until a source is shown again: half of one does nothing good. */
export const QUIET = 1000;

export const LOST = "What this HTML shows could not be loaded.";

const WAY_OUT = "Escape leads back to the text.";
export const WAY_IN = `Use this block. ${WAY_OUT}`;

/** The sizes for the stylesheet. On paper a block is as high as all of it. */
const sizes = (height: number, whole: number | null): CSSProperties => ({
  blockSize: height,
  ...{ "--whole": `${Math.min(Math.max(whole ?? 0, height), 5000)}px` },
});

type Shown = ReturnType<typeof useFrame>;

/** What has to be said or asked about the block, at most one thing. */
function Says({ halt, isLost, waits, isEmpty, allow, again }: Shown) {
  if (isEmpty) {
    return <p className="blk-shown-note">Write or paste HTML below to see it here.</p>;
  }
  if (isLost) {
    return (
      <Note action="Try again" onAction={again}>
        {LOST}
      </Note>
    );
  }
  if (halt !== null) {
    return (
      <Note action="Run them again" onAction={allow}>
        {WHY[halt]}
      </Note>
    );
  }
  return waits ? <Question allow={allow} /> : null;
}

/** The entries of the menu. A reader can stop what runs, whoever wrote it. */
function Actions({ part, shown, reset }: { part: ShownProps; shown: Shown; reset: () => void }) {
  const mayEdit = useCanEdit(part.editor);
  const hasHeight = typeof part.node.attrs["height"] === "number";
  return (
    <>
      <MenuItem icon={RotateCw} onClick={shown.again}>
        Show again
      </MenuItem>
      {shown.forbid && (
        <MenuItem icon={CirclePause} onClick={shown.forbid}>
          Stop its scripts
        </MenuItem>
      )}
      {mayEdit && hasHeight && (
        <MenuItem icon={MoveVertical} onClick={reset}>
          Automatic height
        </MenuItem>
      )}
      {mayEdit && (
        <MenuItem
          icon={Code}
          onClick={() => showAsCode(part, () => part.setAttribute("view", "view", null))}
        >
          Show as code
        </MenuItem>
      )}
    </>
  );
}

/**
 * HTML that somebody wrote, shown as a page would show it. It stands in a frame that reaches nothing
 * (`frame.ts`), in a box of ours with a head of ours, whatever it looks like. A button of ours lies
 * over it until the reader presses that: the keyboard is theirs, and goes in only with them.
 */
export function HtmlBlock(part: ShownProps) {
  const { node, editor, page } = part;
  const room = useRef<HTMLDivElement>(null);
  const html = useSettled(node.textContent, QUIET);
  const onLeave = () => backToText(part);
  const shown = useFrame(room, { page, id: idOf(node) ?? "", html, onLeave });
  const { isIn, isEmpty, enter } = shown;
  const { height, isDragged, reset, handle } = useHeight(part, room, shown.height);
  const mayEdit = useCanEdit(editor);
  useEffect(askBrowser, []);
  return (
    <>
      <ShownHead part={part} icon={AppWindow} label="HTML" status={isIn ? WAY_OUT : ""}>
        <Actions part={part} shown={shown} reset={reset} />
      </ShownHead>
      <Says {...shown} />
      <div className="blk-html-stage" hidden={isEmpty} data-dragged={isDragged || undefined}>
        <div ref={room} className="blk-html-room" style={sizes(height, shown.height)} />
        {!isIn && (
          <button type="button" className="blk-html-enter" aria-label={WAY_IN} onClick={enter}>
            <span aria-hidden="true">Press to use it</span>
          </button>
        )}
      </div>
      {!isEmpty && mayEdit && (
        <div
          role="slider"
          tabIndex={0}
          aria-label="Height"
          aria-orientation="vertical"
          aria-valuemin={HTML_HEIGHT.min}
          aria-valuemax={HTML_HEIGHT.max}
          aria-valuenow={height}
          aria-valuetext={`${height} pixels`}
          className="blk-html-resize"
          {...handle}
        />
      )}
    </>
  );
}
