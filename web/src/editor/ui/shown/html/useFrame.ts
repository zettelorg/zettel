import { type RefObject, useEffect, useRef, useState } from "react";

import type { FrameNews } from "./frame";
import { Frames } from "./frames";

/** What stands in the frame: the source, and whether it has scripts, which do not run. */
interface Drawn {
  html: string;
  hasScript: boolean;
}

interface Shown {
  html: string;
  /** The reader lets the keyboard in: called before the frame has it. */
  onEnter: () => void;
  /** The reader has gone out by the key for that. */
  onLeave: () => void;
}

/** Shows the source of a block in `room`, and again when it changes or somebody asks for it. */
export function useFrame(room: RefObject<HTMLElement | null>, { html, onEnter, onLeave }: Shown) {
  const [drawn, setDrawn] = useState<Drawn | null>(null);
  const [isLost, setLost] = useState(false);
  const [isIn, setIn] = useState(false);
  const [height, setHeight] = useState<number | null>(null);
  const [run, setRun] = useState(0);
  const frames = useRef<Frames | null>(null);
  const isEmpty = html.trim() === "";

  const heed = (news: FrameNews, shown: string) => {
    switch (news.is) {
      case "drawn":
        setDrawn({ html: shown, hasScript: news.hasScript });
        setLost(false);
        return;
      case "height":
        setHeight(news.height);
        return;
      case "lost":
        setLost(true);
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
    const own = new Frames((news, shown) => hear.current(news, shown));
    frames.current = own;
    return () => own.clear();
  }, []);
  useEffect(() => {
    if (isEmpty) frames.current?.clear();
    else if (room.current) frames.current?.show(room.current, html);
  }, [room, html, run, isEmpty]);

  return {
    /** Exactly the source that somebody sees has scripts. */
    hasScript: drawn?.html === html && drawn.hasScript,
    isLost,
    isIn,
    enter: () => {
      onEnter();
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
