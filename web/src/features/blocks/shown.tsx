import { useEffect, useState } from "react";

import { CodeLeaf } from "./leaves";
import type { BlockSources } from "./sources";
import { isShown, sourceOf, type Typed, Waiting } from "./waiting";
import type * as More from "./written";

/**
 * What a block that shows something is at first. Where two versions are compared, one that is not
 * the same in both is its source, so that the reader sees what changed in it.
 */
export type First = "shown" | "source";

export interface ShownProps {
  content: Typed;
  sources: BlockSources;
  first: First;
}

type Written = typeof More;

/** Here once it has come, so that the next block is shown at once and nothing flickers. */
let here: Written | null = null;

/** How far the fetching is. `none`: it was not asked for, or it did not come. */
type Fetched = Written | "coming" | "none";

/**
 * What a reader has of code and of HTML beyond their source: the colours of code, the picture of a
 * diagram, the frame of HTML. It is a file of its own, with more files behind it, and a text
 * without code in a language and without HTML asks for none of it. Every such block of a text asks,
 * and the browser fetches the file once.
 */
function useWritten(isWanted: boolean): Fetched {
  const [written, setWritten] = useState(here);
  const [isLost, setLost] = useState(false);
  const isAsked = isWanted && written === null && !isLost;
  useEffect(() => {
    if (!isAsked) return undefined;
    let isOver = false;
    import("./written").then(
      (come) => {
        here = come;
        if (!isOver) setWritten(come);
      },
      () => {
        if (!isOver) setLost(true);
      },
    );
    return () => {
      isOver = true;
    };
  }, [isAsked]);
  if (written !== null) return written;
  return isAsked ? "coming" : "none";
}

/**
 * A block of code or of HTML, for somebody who reads: as the editor shows it, by the editor's own
 * code. Without that code, as when the connection is gone, it is what it was before there was any:
 * its source, whole and plain.
 */
export function Shown({ content, sources, first }: ShownProps) {
  const written = useWritten(content.type === "html" || content.language !== null);
  if (typeof written === "object") {
    return <written.Written content={content} sources={sources} first={first} />;
  }
  if (written === "coming" && first === "shown" && isShown(content)) {
    return <Waiting content={content} />;
  }
  return <CodeLeaf content={sourceOf(content)} sources={sources} />;
}
