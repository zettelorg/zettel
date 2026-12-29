import { type ReactNode, useEffect, useState } from "react";

// Only what the editor calls these two: nothing of what shows a block is fetched for them.
import type { MERMAID } from "@/ui/shown/diagram/language";
import type { UNKNOWN } from "@/ui/shown/html/height";

import { CodeLeaf, type LeafProps } from "./leaves";
import type * as ShownParts from "./shownParts";
import { Unshown, Waiting } from "./unshown";

/**
 * The language of a diagram, and how high an HTML block is before it has said so: the editor's own
 * word and number, and `tsc` fails when they differ. They are written here once more because the
 * files that have them would be fetched by every reader.
 */
const LANGUAGE: typeof MERMAID = "mermaid";
const UNKNOWN_HEIGHT: typeof UNKNOWN = 120;

export const DIAGRAM_LOST = "This diagram could not be drawn.";
export const HTML_LOST = "This HTML could not be shown.";

/**
 * What a block that shows something is at first. Where two versions are compared, one that is not
 * the same in both is its source, so that the reader sees what changed in it.
 */
export type First = "shown" | "source";

type Code = LeafProps<"code">["content"];

interface ComparedProps {
  content: Code;
  sources: LeafProps<"code">["sources"];
  words: string;
  /** What the button says that shows the block. */
  shows: string;
  children: ReactNode;
}

/**
 * A block that changed between two versions: its source, until the reader asks for what it shows.
 * That is asked of this block alone and kept nowhere. Nothing is fetched for it before.
 */
function Compared({ content, sources, words, shows, children }: ComparedProps) {
  const [isShown, setShown] = useState(false);
  const turn = () => setShown(!isShown);
  return (
    <Unshown
      content={content}
      sources={sources}
      why={{ is: "changed", isShown, shows, turn }}
      words={words}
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

function Diagram({ content, sources }: LeafProps<"code">) {
  const { fetched, again } = useParts();
  switch (fetched.is) {
    case "fetching":
      return <Waiting name="Loading the diagram" room="rb-diagram-waiting" />;
    case "lost":
      return (
        <Unshown
          content={content}
          sources={sources}
          why={{ is: "lost", again }}
          words={DIAGRAM_LOST}
        />
      );
    case "here":
      return <fetched.parts.Drawn content={content} sources={sources} />;
  }
}

/** Whether code is shown as the diagram that it describes. Where nothing is written, nothing is drawn. */
const isDiagram = ({ language, text }: Code): boolean =>
  language === LANGUAGE && text.trim() !== "";

/**
 * A block of code, for somebody who reads: the picture of a diagram, as the editor draws it, and
 * everything else as it was typed.
 */
export function CodeOrDiagram({ first, ...props }: LeafProps<"code"> & { first: First }) {
  if (!isDiagram(props.content)) return <CodeLeaf {...props} />;
  const diagram = <Diagram {...props} />;
  if (first === "shown") return diagram;
  return (
    <Compared
      {...props}
      words="This diagram changed, so its source is shown."
      shows="Show the diagram"
    >
      {diagram}
    </Compared>
  );
}

/** The source of an HTML block, as code. */
const sourceOf = ({ text }: LeafProps<"html">["content"]): Code => ({
  type: "code",
  language: "html",
  text,
});

function Html({ content, sources }: LeafProps<"html">) {
  const { fetched, again } = useParts();
  switch (fetched.is) {
    case "fetching":
      return (
        <Waiting
          name="Loading the HTML block"
          room="rb-html-waiting"
          height={content.height ?? UNKNOWN_HEIGHT}
        />
      );
    case "lost":
      return (
        <Unshown
          content={sourceOf(content)}
          sources={sources}
          why={{ is: "lost", again }}
          words={HTML_LOST}
        />
      );
    case "here":
      return <fetched.parts.Framed content={content} sources={sources} />;
  }
}

/**
 * An HTML block, for somebody who reads: what it shows, in the frame that the editor shows it in,
 * where no script of it runs. One without a source has nothing to show.
 */
export function ShownHtml({ first, ...props }: LeafProps<"html"> & { first: First }) {
  const { content, sources } = props;
  const source = sourceOf(content);
  if (content.text.trim() === "") return <CodeLeaf content={source} sources={sources} />;
  const html = <Html {...props} />;
  if (first === "shown") return html;
  return (
    <Compared
      content={source}
      sources={sources}
      words="This HTML block changed, so its source is shown."
      shows="Show what the HTML shows"
    >
      {html}
    </Compared>
  );
}
