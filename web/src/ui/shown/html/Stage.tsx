import type { CSSProperties, RefObject } from "react";

import { WAY_IN } from "./words";

import "./html.css";

/** The sizes for the stylesheet. On paper a block is as high as all of it. */
const sizes = (height: number, whole: number | null): CSSProperties => ({
  blockSize: height,
  ...{ "--whole": `${Math.min(Math.max(whole ?? 0, height), 5000)}px` },
});

interface StageProps {
  /** Where `useFrame` puts the frame. */
  room: RefObject<HTMLDivElement | null>;
  /** The button that lies over the frame, for whoever gives the keyboard back to it. */
  way?: RefObject<HTMLButtonElement | null>;
  height: number;
  /** How high all of what is shown is, as far as it has said. */
  whole: number | null;
  /** The reader has pressed the button: what they type goes into the frame. */
  isIn: boolean;
  isHidden: boolean;
  /** The frame takes no pointer meanwhile, which whoever drags something over it needs. */
  isDragged?: boolean;
  onEnter: () => void;
}

/**
 * Where the frame of a block stands, with a button of ours over it until the reader presses that:
 * the keyboard is theirs, and goes in only with them.
 */
export function Stage({
  room,
  way,
  height,
  whole,
  isIn,
  isHidden,
  isDragged,
  onEnter,
}: StageProps) {
  return (
    <div
      className="blk-html-stage"
      hidden={isHidden}
      data-dragged={isDragged === true || undefined}
    >
      <div ref={room} className="blk-html-room" style={sizes(height, whole)} />
      {!isIn && (
        <button
          ref={way}
          type="button"
          className="blk-html-enter"
          aria-label={WAY_IN}
          onClick={onEnter}
        >
          <span aria-hidden="true">Press to use it</span>
        </button>
      )}
    </div>
  );
}
