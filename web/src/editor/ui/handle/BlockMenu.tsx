import type { Editor } from "@tiptap/core";
import { ArrowDown, ArrowUp, Copy, Palette, Repeat2, Trash2 } from "lucide-react";

import type { BlockColor } from "@/api/types";
import { MenuItem, MenuSeparator, MenuSub, tagColors } from "@/ui";

import { deleteBlocks, duplicateBlocks, moveDown, moveUp } from "../../flat/moving";
import { turnInto } from "../../flat/turnInto";
import { TEXT_CHOICES } from "../slash/catalogue";
import { TableMenuItems } from "../table/TableMenu";
import { useEditorValue } from "../useEditorValue";
import { onBlock, paint } from "./actions";

const COLOUR_NAMES: Record<BlockColor, string> = {
  grey: "Grey",
  blue: "Blue",
  green: "Green",
  amber: "Amber",
  rose: "Rose",
  violet: "Violet",
};

/** What the kind of block at `index` is, to know which entries make sense for it. */
function useBlockKind(editor: Editor, index: number) {
  const node = useEditorValue(editor, (state) => state.doc.maybeChild(index));
  return {
    isText: node?.isTextblock === true,
    isCallout: node?.attrs["kind"] === "callout",
    isTable: node?.type.name === "table",
  };
}

/** What can be done with a block as a whole. Every entry is also a key, or a drag of the handle. */
export function BlockMenuItems({ editor, index }: { editor: Editor; index: number }) {
  const { isText, isCallout, isTable } = useBlockKind(editor, index);
  return (
    <>
      {isTable && <TableMenuItems editor={editor} index={index} />}
      {isText && (
        <MenuSub label="Turn into" icon={Repeat2}>
          {TEXT_CHOICES.map(({ id, label, icon, make }) => (
            <MenuItem
              key={id}
              icon={icon}
              onClick={() => {
                if (make.is === "text") onBlock(editor, index, turnInto(make.target));
              }}
            >
              {label}
            </MenuItem>
          ))}
        </MenuSub>
      )}
      {isCallout && (
        <MenuSub label="Colour" icon={Palette}>
          {tagColors.map((color) => (
            <MenuItem key={color} onClick={() => onBlock(editor, index, paint(color))}>
              {COLOUR_NAMES[color]}
            </MenuItem>
          ))}
        </MenuSub>
      )}
      {(isText || isCallout) && <MenuSeparator />}
      <MenuItem
        icon={Copy}
        shortcut="Ctrl D"
        aria-keyshortcuts="Control+D"
        onClick={() => onBlock(editor, index, duplicateBlocks)}
      >
        Duplicate
      </MenuItem>
      <MenuItem
        icon={ArrowUp}
        shortcut="Ctrl Shift ↑"
        aria-keyshortcuts="Control+Shift+ArrowUp"
        onClick={() => onBlock(editor, index, moveUp)}
      >
        Move up
      </MenuItem>
      <MenuItem
        icon={ArrowDown}
        shortcut="Ctrl Shift ↓"
        aria-keyshortcuts="Control+Shift+ArrowDown"
        onClick={() => onBlock(editor, index, moveDown)}
      >
        Move down
      </MenuItem>
      <MenuSeparator />
      <MenuItem
        icon={Trash2}
        tone="danger"
        shortcut="Del"
        aria-keyshortcuts="Delete"
        onClick={() => onBlock(editor, index, deleteBlocks)}
      >
        Delete
      </MenuItem>
    </>
  );
}
