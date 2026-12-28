import { type RefObject, useEffect, useRef, useState } from "react";

import type { BlockName } from "./agreed";
import type { FrameNews } from "./frame";
import { Frames, type Showing } from "./frames";
import { useScripts } from "./useScripts";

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
  const { source, by, halt, end, ...answer } = useScripts(block, html);
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [isLost, setLost] = useState(false);
  const [isIn, setIn] = useState(false);
  const [height, setHeight] = useState<number | null>(null);
  const [run, setRun] = useState(0);
  const frames = useRef<Frames | null>(null);
  const isEmpty = html.trim() === "";

  const heed = (news: FrameNews, showing: Showing) => {
    switch (news.is) {
      case "drawn":
        setDrawn({ html: showing.html, waits: news.waits });
        setLost(false);
        return;
      case "height":
        setHeight(news.height);
        return;
      case "lost":
        setLost(true);
        return;
      case "ended":
        if (showing.by) end(showing.html, showing.by, news.why);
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
    const own = new Frames((news, showing) => hear.current(news, showing));
    frames.current = own;
    return () => own.clear();
  }, []);
  useEffect(() => {
    if (isEmpty) frames.current?.clear();
    else if (room.current && by !== undefined) {
      void frames.current?.show(room.current, { html, source, by });
    }
  }, [room, html, source, by, run, isEmpty]);

  const isStanding = drawn?.html === html;
  return {
    ...answer,
    halt,
    runs: by != null,
    /** Exactly the source that somebody sees has scripts, and no yes lets them run. */
    waits: isStanding && drawn.waits,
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
