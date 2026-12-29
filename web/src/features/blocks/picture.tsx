import { Picture, TOO_SLOW, useDrawing } from "@/ui/shown/diagram";

import { Coloured } from "./coloured";
import type { LeafProps } from "./leaves";
import { Unshown } from "./unshown";
import { Waiting } from "./waiting";
import { DIAGRAM_LOST } from "./written";

/** Nobody can change the source here, so nothing is said of where in it the mistake is. */
const MISTAKEN = "This diagram has a mistake in it, so it cannot be drawn.";

/**
 * A diagram as its picture: drawn by the code that draws it in the editor, in the theme of the
 * reader, and again when that changes. What is shown is the picture as an image, so nothing of a
 * stranger's source becomes a part of this page. There is nothing to edit: no menu, and of a mistake
 * only that there is one.
 */
export function Drawn({ content, sources }: LeafProps<"code">) {
  const { drawing, mistake, isEmpty, again } = useDrawing(content.text);
  if (isEmpty) return <Coloured content={content} sources={sources} />;
  // A picture that is there stays, as in the editor, also when it could not be drawn anew.
  if (drawing !== null) {
    return (
      <div className="rb-code pt-1.5">
        <Picture drawing={drawing} />
      </div>
    );
  }
  if (mistake === null) return <Waiting content={content} />;
  switch (mistake.is) {
    case "source":
      return (
        <Unshown content={content} sources={sources} why={{ is: "mistaken" }} words={MISTAKEN} />
      );
    // It was ended once, and is not drawn again.
    case "slow":
      return (
        <Unshown content={content} sources={sources} why={{ is: "mistaken" }} words={TOO_SLOW} />
      );
    // Only what could not be fetched can be tried again.
    case "lost":
      return (
        <Unshown
          content={content}
          sources={sources}
          why={{ is: "lost", again }}
          words={DIAGRAM_LOST}
        />
      );
  }
}
