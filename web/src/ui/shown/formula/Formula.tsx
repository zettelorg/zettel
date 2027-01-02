import { useLayoutEffect, useRef, useState } from "react";

import { drawInto } from "./element";
import { wordsOf } from "./formulas";

interface FormulaProps {
  source: string;
  /** On a line of its own. What is wrong with it is said below it then. */
  isDisplay?: boolean;
}

/** A formula in the notation of LaTeX, as what it says. What it is drawn with has no part of a page's own. */
export function Formula({ source, isDisplay = false }: FormulaProps) {
  const place = useRef<HTMLSpanElement>(null);
  const [words, setWords] = useState<string | null>(null);
  useLayoutEffect(() => {
    if (place.current === null) return undefined;
    return drawInto(place.current, { source, isDisplay }, (read) => {
      setWords(read.is === "read" ? null : wordsOf(read));
    });
  }, [source, isDisplay]);
  const drawn = <span ref={place} className="formula" data-display={isDisplay ? "" : undefined} />;
  if (!isDisplay) return drawn;
  return (
    <div className="formula-own">
      {drawn}
      <p role="status" className="formula-note">
        {words}
      </p>
    </div>
  );
}
