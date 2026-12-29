import { Code, MoveVertical, RotateCw } from "lucide-react";
import { useRef } from "react";
import { flushSync } from "react-dom";

import { MenuItem } from "@/ui";
import { HTML_HEIGHT, HtmlIcon, Says as Said, Stage, useFrame, WAY_OUT } from "@/ui/shown/html";

import { useCanEdit } from "../../useCanEdit";
import { makeWay } from "../embed/pressed";
import type { ShownProps } from "../Shown";
import { backToText, showAsCode, ShownHead } from "../ShownHead";
import { useSettled } from "../useSettled";
import { useHeight } from "./useHeight";

/** How long nobody types until a source is shown again: half of one does nothing good. */
export const QUIET = 1000;

type Shown = ReturnType<typeof useFrame>;

/** What has to be said about the block, at most one thing. */
function Says(shown: Shown) {
  if (shown.isEmpty) {
    return <p className="blk-shown-note">Write or paste HTML below to see it here.</p>;
  }
  return <Said {...shown} />;
}

/** The entries of the menu. */
function Actions({ part, shown, reset }: { part: ShownProps; shown: Shown; reset: () => void }) {
  const mayEdit = useCanEdit(part.editor);
  const hasHeight = typeof part.node.attrs["height"] === "number";
  return (
    <>
      <MenuItem icon={RotateCw} onClick={shown.again}>
        Show again
      </MenuItem>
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
 * HTML that somebody wrote, shown as a page would show it, but for its scripts: nothing in it runs. It
 * stands in a frame that reaches nothing (`ui/shown/html/frame.ts`), in a box of ours with a head of
 * ours, whatever it looks like. A button of ours lies over it until the reader presses that: the
 * keyboard is theirs, and goes in only with them. That press makes a card of the player of another
 * site that the page shows, at once: a frame that runs scripts could take the keyboard from this
 * one, and nothing would tell the page. Where a text is only read, the same frame shows it
 * (`features/blocks`).
 */
export function HtmlBlock(part: ShownProps) {
  const { node, editor } = part;
  const room = useRef<HTMLDivElement>(null);
  const html = useSettled(node.textContent, QUIET);
  const onLeave = () => backToText(part);
  const onEnter = () => flushSync(() => makeWay(editor));
  const shown = useFrame(room, { html, onEnter, onLeave });
  const { isIn, isEmpty, enter } = shown;
  const { height, isDragged, reset, handle } = useHeight(part, room, shown.height);
  const mayEdit = useCanEdit(editor);
  return (
    <>
      <ShownHead part={part} icon={HtmlIcon} label="HTML" status={isIn ? WAY_OUT : ""}>
        <Actions part={part} shown={shown} reset={reset} />
      </ShownHead>
      <Says {...shown} />
      <Stage
        room={room}
        height={height}
        whole={shown.height}
        isIn={isIn}
        isHidden={isEmpty}
        isDragged={isDragged}
        onEnter={enter}
      />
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
