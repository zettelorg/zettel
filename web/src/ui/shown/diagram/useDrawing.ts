import { useEffect, useState } from "react";

import { useTheme } from "../../theme";

import { draw, type Drawing } from "./draw";
import { type Mistake, mistakeOf } from "./library";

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
  const isEmpty = source.trim() === "";
  useEffect(() => {
    if (isEmpty) return;
    let isOver = false;
    const keep = async () => {
      try {
        const drawing = await draw(source, theme);
        if (!isOver) setDrawn({ drawing, mistake: null });
      } catch (error) {
        const mistake = await mistakeOf(error);
        if (!isOver) setDrawn(({ drawing }) => ({ drawing, mistake }));
      }
    };
    void keep();
    return () => {
      isOver = true;
    };
  }, [source, theme, run, isEmpty]);
  const shown: Drawn = isEmpty ? { drawing: null, mistake: null } : drawn;
  return { ...shown, isEmpty, again: () => setRun((before) => before + 1) };
}
