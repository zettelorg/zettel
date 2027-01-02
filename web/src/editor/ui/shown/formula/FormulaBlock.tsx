import { Code, Sigma } from "lucide-react";

import { MenuItem } from "@/ui";
import { Formula } from "@/ui/shown/formula/Formula";

import { useCanEdit } from "../../useCanEdit";
import type { ShownProps } from "../Shown";
import { showAsCode, ShownHead } from "../ShownHead";
import { useSettled } from "../useSettled";

/** How long nobody types until a formula is drawn again. It is small, and seen while it is written. */
const QUIET = 100;

/** A formula drawn from the text of a block of code in the language `math`. */
export function FormulaBlock(part: ShownProps) {
  const { node, editor, setAttribute } = part;
  const source = useSettled(node.textContent, QUIET);
  const mayEdit = useCanEdit(editor);
  return (
    <>
      <ShownHead part={part} icon={Sigma} label="Formula">
        {mayEdit && (
          <MenuItem
            icon={Code}
            onClick={() => showAsCode(part, () => setAttribute("language", "language", null))}
          >
            Show as code
          </MenuItem>
        )}
      </ShownHead>
      {source.trim() === "" ? (
        <p className="blk-shown-note">
          Write a formula below in the notation of LaTeX, such as “\frac&#123;a&#125;&#123;b&#125;”.
        </p>
      ) : (
        <div className="blk-formula">
          <Formula source={source} isDisplay />
        </div>
      )}
    </>
  );
}
