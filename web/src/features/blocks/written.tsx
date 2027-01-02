import { type ReactNode, useEffect, useState } from "react";

import { Coloured } from "./coloured";
import type { ShownProps } from "./shown";
import type * as ShownParts from "./shownParts";
import { Unshown } from "./unshown";
import { CALLED, isShown, showsOf, sourceOf, type Typed, Waiting } from "./waiting";

export const DIAGRAM_LOST = "This diagram could not be drawn.";
export const HTML_LOST = "This HTML could not be shown.";

const LOST = {
  html: HTML_LOST,
  diagram: DIAGRAM_LOST,
  formula: "This formula could not be drawn.",
} as const;

interface ComparedProps {
  content: Typed;
  sources: ShownProps["sources"];
  children: ReactNode;
}

/**
 * A block that changed between two versions: its source, until the reader asks for what it shows.
 * That is asked of this block alone and kept nowhere. Nothing is fetched for it before.
 */
function Compared({ content, sources, children }: ComparedProps) {
  const [isShown, setShown] = useState(false);
  const turn = () => setShown(!isShown);
  const shows = showsOf(content);
  return (
    <Unshown
      content={sourceOf(content)}
      sources={sources}
      why={{
        is: "changed",
        isShown,
        shows: shows === "html" ? "Show what the HTML shows" : `Show the ${CALLED[shows]}`,
        turn,
      }}
      words={`This ${CALLED[shows]} changed, so its source is shown.`}
    >
      {children}
    </Unshown>
  );
}

type Parts = typeof ShownParts;

/** Here once it has come, so that the next block is shown at once and nothing flickers. */
let here: Parts | null = null;

/**
 * What draws a diagram and frames HTML. It is a file of its own, and the library that draws is
 * another one behind it: a text with neither kind of block asks for none of it. Every block of a
 * text asks, and the browser fetches the file once.
 */
async function parts(): Promise<Parts> {
  here = await import("./shownParts");
  return here;
}

/** How far the fetching is. */
type Fetched = { is: "fetching" } | { is: "lost" } | { is: "here"; parts: Parts };

const now = (): Fetched => (here === null ? { is: "fetching" } : { is: "here", parts: here });

/** What shows a block, once it is here, and a way to ask for it again after it could not be fetched. */
function useParts() {
  const [fetched, setFetched] = useState(now);
  const [run, setRun] = useState(0);
  useEffect(() => {
    let isOver = false;
    const keep = (next: Fetched) => {
      if (!isOver) setFetched(next);
    };
    void parts().then(
      (come) => keep({ is: "here", parts: come }),
      () => keep({ is: "lost" }),
    );
    return () => {
      isOver = true;
    };
  }, [run]);
  const again = () => {
    setFetched({ is: "fetching" });
    setRun((before) => before + 1);
  };
  return { fetched, again };
}

/** The picture of a diagram, or HTML in its frame, by what the editor shows them with. */
function AsMade({ content, sources }: { content: Typed; sources: ShownProps["sources"] }) {
  const { fetched, again } = useParts();
  switch (fetched.is) {
    case "fetching":
      return <Waiting content={content} />;
    case "lost":
      return (
        <Unshown
          content={sourceOf(content)}
          sources={sources}
          why={{ is: "lost", again }}
          words={LOST[showsOf(content)]}
        />
      );
    case "here":
      if (content.type === "html") {
        return <fetched.parts.Framed content={content} sources={sources} />;
      }
      return showsOf(content) === "formula" ? (
        <fetched.parts.SetFormula content={content} sources={sources} />
      ) : (
        <fetched.parts.Drawn content={content} sources={sources} />
      );
  }
}

/**
 * A block of code or of HTML as the editor shows it: code in its colours, the picture of a diagram,
 * HTML in the frame where no script of it runs. Only `shown.tsx` asks for this file: whatever else
 * imported it, or one of the files behind it, would have every reader fetch it.
 */
export function Written({ content, sources, first }: ShownProps) {
  if (!isShown(content)) return <Coloured content={sourceOf(content)} sources={sources} />;
  const made = <AsMade content={content} sources={sources} />;
  if (first === "shown") return made;
  return (
    <Compared content={content} sources={sources}>
      {made}
    </Compared>
  );
}
