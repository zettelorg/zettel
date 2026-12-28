import { Code, FileCode, Image as ImageIcon, Workflow } from "lucide-react";
import { useState } from "react";

import { Button, Dialog, MenuItem } from "@/ui";

import { useCanEdit } from "../../useCanEdit";
import type { ShownProps } from "../Shown";
import { showAsCode, ShownHead } from "../ShownHead";
import { useSettled } from "../useSettled";
import { copyPicture, copySvg } from "./copy";
import { addressOf, type Drawing } from "./draw";
import type { Mistake } from "./library";
import { useDrawing } from "./useDrawing";

/** How long nobody types until a diagram is drawn again. */
export const QUIET = 300;

/** The picture as wide as the window lets it be. A click shows it as large as it is, to scroll in. */
function Large({ drawing }: { drawing: Drawing }) {
  const [isWhole, setWhole] = useState(true);
  const { name, width, height } = drawing;
  return (
    <button
      type="button"
      className="blk-diagram-large"
      aria-label={isWhole ? `${name}. Show it larger.` : `${name}. Show all of it.`}
      data-whole={isWhole || undefined}
      style={{ inlineSize: isWhole ? "100%" : `max(${width}px, 200%)` }}
      onClick={() => setWhole(!isWhole)}
    >
      <img src={addressOf(drawing)} width={width} height={height} alt={name} draggable={false} />
    </button>
  );
}

/** The picture in the page. A click makes it large. */
function Picture({ drawing }: { drawing: Drawing }) {
  const { name, width, height } = drawing;
  return (
    <Dialog
      title={name}
      className="max-w-[min(96vw,100rem)]"
      trigger={
        <button type="button" className="blk-diagram" aria-label={`${name}. Show it large.`}>
          <img src={addressOf(drawing)} width={width} height={height} alt="" draggable={false} />
        </button>
      }
    >
      <Large drawing={drawing} />
    </Dialog>
  );
}

/** What is wrong, in words, while the last picture stays. */
function MistakeNote({ mistake, again }: { mistake: Mistake; again: () => void }) {
  if (mistake.is === "source") {
    return (
      <p role="status" className="blk-shown-note blk-diagram-mistake">
        {mistake.words}
      </p>
    );
  }
  return (
    <div className="blk-shown-note">
      <span role="status">What draws diagrams could not be loaded.</span>
      <Button size="sm" variant="outline" onClick={again}>
        Try again
      </Button>
    </div>
  );
}

/** A diagram drawn from the text of a block of code in the language Mermaid. */
export function Diagram(part: ShownProps) {
  const { node, editor, setAttribute } = part;
  const { drawing, mistake, isEmpty, again } = useDrawing(useSettled(node.textContent, QUIET));
  const mayEdit = useCanEdit(editor);
  return (
    <>
      <ShownHead part={part} icon={Workflow} label="Diagram">
        <MenuItem
          icon={FileCode}
          disabled={!drawing}
          onClick={() => drawing && void copySvg(drawing)}
        >
          Copy as SVG
        </MenuItem>
        <MenuItem
          icon={ImageIcon}
          disabled={!drawing}
          onClick={() => drawing && void copyPicture(drawing)}
        >
          Copy as picture
        </MenuItem>
        {mayEdit && (
          <MenuItem
            icon={Code}
            onClick={() => showAsCode(part, () => setAttribute("language", "language", null))}
          >
            Show as code
          </MenuItem>
        )}
      </ShownHead>
      {isEmpty && (
        <p className="blk-shown-note">
          Describe a diagram below, such as “flowchart LR” and on the next line “A --&gt; B”.
        </p>
      )}
      {drawing && <Picture drawing={drawing} />}
      {!isEmpty && mistake && <MistakeNote mistake={mistake} again={again} />}
    </>
  );
}
