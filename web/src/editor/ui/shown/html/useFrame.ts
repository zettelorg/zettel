import { type RefObject, useEffect, useRef, useState } from "react";

import { type BlockName, nameOf } from "./agreed";
import type { FrameNews } from "./frame";
import { Frames } from "./frames";
import { type Halt, useScripts } from "./useScripts";

/** What stands in the frame: the source, and whether it has scripts that do not run. */
interface Drawn {
  html: string;
  waits: boolean;
}

interface Shown extends BlockName {
  html: string;
  /** The reader has gone out by the key for that. */
  onLeave: () => void;
}

/** Shows the source of a block in `room`, and again when it changes or somebody asks for it. */
export function useFrame(room: RefObject<HTMLElement | null>, { html, onLeave, ...block }: Shown) {
  const { page, id } = block;
  const { runs, halt, end, ...answer } = useScripts(block, html);
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [isLost, setLost] = useState(false);
  const [isIn, setIn] = useState(false);
  const [height, setHeight] = useState<number | null>(null);
  const [run, setRun] = useState(0);
  const frames = useRef<Frames | null>(null);
  const isEmpty = html.trim() === "";

  const heed = (news: FrameNews, source: string) => {
    switch (news.is) {
      case "drawn":
        setDrawn({ html: source, waits: news.waits });
        setLost(false);
        return;
      case "height":
        setHeight(news.height);
        return;
      case "lost":
        setLost(true);
        return;
      case "ended":
        end(source, news.why);
        return;
      case "left":
        setIn(false);
        if (news.byKey) onLeave();
    }
  };
  const hear = useRef(heed);
  useEffect(() => {
    hear.current = heed;
  });
  useEffect(() => {
    const own = new Frames(nameOf({ page, id }), (news, source) => hear.current(news, source));
    frames.current = own;
    return () => own.clear();
  }, [page, id]);
  useEffect(() => {
    if (isEmpty) frames.current?.clear();
    else if (room.current && runs !== null) void frames.current?.show(room.current, html, runs);
  }, [room, page, id, html, runs, run, isEmpty]);

  const isStanding = drawn?.html === html;
  return {
    ...answer,
    halt: halt satisfies Halt | null,
    runs: runs === true,
    /** Exactly the source that somebody sees has scripts, and nobody has decided about them. */
    waits: isStanding && drawn.waits && halt === null,
    isLost,
    isIn,
    enter: () => {
      frames.current?.enter();
      setIn(true);
    },
    height,
    isEmpty,
    again: () => {
      setLost(false);
      setRun((before) => before + 1);
    },
  };
}
