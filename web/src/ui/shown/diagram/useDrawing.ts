import { useEffect, useState } from "react";

import { useTheme } from "../../theme";

import { draw, type Drawing, tryAgain } from "./draw";
import type { Mistake } from "./mistake";

interface Drawn {
  /** The last one that could be drawn. */
  drawing: Drawing | null;
  mistake: Mistake | null;
}

/** Draws a source, and again when it or the theme changes. A mistake leaves the last picture there. */
export function useDrawing(source: string) {
  const { resolved: theme } = useTheme();
  const [drawn, setDrawn] = useState<Drawn>({ drawing: null, mistake: null });
  const [run, setRun] = useState(0);
  /** Somebody asked for it once more, and waits. */
  const [isTrying, setTrying] = useState(false);
  const isEmpty = source.trim() === "";
  useEffect(() => {
    if (isEmpty) return undefined;
    let isOver = false;
    const { drawn, drop } = draw(source, theme);
    void drawn.then((got) => {
      if (isOver) return;
      setTrying(false);
      if (got.is === "drawn") setDrawn({ drawing: got.drawing, mistake: null });
      else setDrawn(({ drawing }) => ({ drawing, mistake: got.mistake }));
    });
    return () => {
      isOver = true;
      drop();
    };
  }, [source, theme, run, isEmpty]);
  const shown: Drawn = isEmpty ? { drawing: null, mistake: null } : drawn;
  const again = () => {
    tryAgain(source);
    setTrying(true);
    setRun((before) => before + 1);
  };
  return { ...shown, isEmpty, isTrying, again };
}
