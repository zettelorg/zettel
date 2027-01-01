import { IconButton, Tooltip } from "@/ui";

import { focusText } from "../../focusText";
import { ALIGNS, alignOf, storedAlign } from "./align";
import { leaveOnEscape } from "./controls";
import type { FilePartProps } from "./pieces";

/**
 * The buttons on a picture that say where on its line it is. They are there while the pointer is on
 * the picture, and while its block is chosen, which is also how a finger or the keyboard gets them.
 */
export function AlignBar({ part }: { part: FilePartProps }) {
  const now = alignOf(part.node);
  return (
    <div role="group" aria-label="Alignment" className="blk-align">
      {ALIGNS.map(({ align, label, icon }) => (
        <Tooltip key={align} content={label}>
          <IconButton
            icon={icon}
            label={label}
            pressed={align === now}
            onKeyDown={leaveOnEscape(part)}
            onClick={(event) => {
              if (align !== now) part.setAttribute("align", "align", storedAlign(align));
              // Whoever pressed it with the mouse goes on writing.
              if (event.detail > 0) focusText(part.editor);
            }}
          />
        </Tooltip>
      ))}
    </div>
  );
}
