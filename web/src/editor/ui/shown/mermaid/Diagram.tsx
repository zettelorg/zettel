import { Code, FileCode, Image as ImageIcon, Workflow } from "lucide-react";

import { Button, MenuItem } from "@/ui";
import { type Mistake, Picture, TOO_SLOW, useDrawing } from "@/ui/shown/diagram";

import { useCanEdit } from "../../useCanEdit";
import type { ShownProps } from "../Shown";
import { showAsCode, ShownHead } from "../ShownHead";
import { useSettled } from "../useSettled";
import { copyPicture, copySvg } from "./copy";

/** How long nobody types until a diagram is drawn again. */
export const QUIET = 300;

interface MistakeProps {
  mistake: Mistake;
  again: () => void;
  isTrying: boolean;
}

/** What is wrong, in words, while the last picture stays. */
function MistakeNote({ mistake, again, isTrying }: MistakeProps) {
  if (mistake.is === "source") {
    return (
      <p role="status" className="blk-shown-note blk-diagram-mistake">
        {mistake.words}
      </p>
    );
  }
  return (
    <div className="blk-shown-note">
      <span role="status">
        {mistake.is === "slow" ? TOO_SLOW : "What draws diagrams could not be loaded."}
      </span>
      <Button size="sm" variant="outline" loading={isTrying} onClick={again}>
        Try again
      </Button>
    </div>
  );
}

/** A diagram drawn from the text of a block of code in the language Mermaid. */
export function Diagram(part: ShownProps) {
  const { node, editor, setAttribute } = part;
  const { drawing, mistake, isEmpty, again, isTrying } = useDrawing(
    useSettled(node.textContent, QUIET),
  );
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
      {!isEmpty && mistake && <MistakeNote mistake={mistake} again={again} isTrying={isTrying} />}
    </>
  );
}
