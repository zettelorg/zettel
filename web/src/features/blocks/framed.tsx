import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { Head } from "@/ui/shown/Head";
import {
  follow,
  HtmlIcon,
  type Own,
  Says,
  Stage,
  UNKNOWN,
  useFrame,
  WAY_OUT,
  within,
} from "@/ui/shown/html";

import { focusStill } from "@/lib/focus";
import type { LeafProps } from "./leaves";
import { makeWay } from "./players";

/** How high a block is by itself: as what it shows, within limits. */
function useOwnHeight(said: number | null): number {
  const [own, setOwn] = useState<Own | null>(null);
  const next = said === null ? own : follow(own, said);
  if (next !== own) setOwn(next);
  return next?.height ?? UNKNOWN;
}

/**
 * HTML that somebody wrote, shown as the editor shows it and by the same code: in the frame that
 * reaches nothing (`ui/shown/html/frame.ts`), where no script of it runs, below a head of ours that
 * says what it is, whatever it looks like. A button of ours lies over it until the reader presses
 * that, and Escape gives the keyboard back to that button. Nobody can change anything here: there
 * is no menu, and the block is as high as its writer made it.
 */
export function Framed({ content, sources }: LeafProps<"html">) {
  const room = useRef<HTMLDivElement>(null);
  const way = useRef<HTMLButtonElement>(null);
  const isBack = useRef(false);
  const onLeave = () => {
    isBack.current = true;
  };
  const { playing } = sources;
  // The player of another site is closed first, so that no frame of one stands beside the one that the reader is in.
  const onEnter = () => {
    if (playing !== undefined) flushSync(() => makeWay(playing));
  };
  const shown = useFrame(room, {
    html: content.text,
    onEnter,
    onLeave,
  });
  const { isIn } = shown;
  useEffect(() => {
    if (isIn || !isBack.current) return;
    isBack.current = false;
    focusStill(way.current);
  }, [isIn]);
  const own = useOwnHeight(shown.height);
  return (
    <div className="rb-code blk-html-read">
      <Head icon={HtmlIcon} label="HTML" status={isIn ? WAY_OUT : ""} />
      <Says {...shown} />
      <Stage
        room={room}
        way={way}
        height={content.height === null ? own : within(content.height)}
        whole={shown.height}
        isIn={isIn}
        isHidden={false}
        onEnter={shown.enter}
      />
    </div>
  );
}
