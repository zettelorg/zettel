import type { Editor } from "@tiptap/core";
import { AlignCenter, ArrowDown, ArrowUp, Copy, Palette, Repeat2, Trash2 } from "lucide-react";

import { isApple, modKey } from "@/lib/platform";
import { MenuCheckboxItem, MenuItem, MenuSeparator, MenuSub } from "@/ui";

import { idOf } from "../../flat/model";
import { duplicateBlocks, moveDown, moveUp } from "../../flat/moving";
import { turnInto } from "../../flat/turnInto";
import { hasLongLines, isWrapped, WRAP_LINES } from "../code/longLines";
import { ALIGNS } from "../files/align";
import { colourName, COLOURS } from "../format/colours";
import { deleteChosen } from "../select/deleting";
import { TEXT_CHOICES } from "../slash/catalogue";
import { BLOCK_LOOKS } from "../slash/looks";
import { TableMenuItems } from "../table/TableMenu";
import { useEditorValue } from "../useEditorValue";
import { alignPictures, onBlock, paint, wrapLines } from "./actions";

/** What kind of block it is by now, to know which entries make sense for it. */
function useBlockKind(editor: Editor, id: string) {
  const node = useEditorValue(
    editor,
    (state) => state.doc.children.find((block) => idOf(block) === id) ?? null,
  );
  return {
    isText: node?.isTextblock === true,
    isCallout: node?.attrs["kind"] === "callout",
    isTable: node?.type.name === "table",
    isPicture: node?.type.name === "image",
    /** Whether the long lines of code are broken, and `null` for what is no code. */
    isWrapped: node && hasLongLines(node) ? isWrapped(node) : null,
  };
}

/** The key that goes with a letter, as it is printed and as it is named for a screen reader. */
const modKeys = () => ({ shown: modKey(), named: isApple() ? "Meta" : "Control" });

/** What code and pictures have besides: how long lines are shown, and where the picture is. */
function LookItems({ editor, id }: { editor: Editor; id: string }) {
  const { isPicture, isWrapped: wrapped } = useBlockKind(editor, id);
  if (wrapped !== null) {
    return (
      <MenuCheckboxItem
        checked={wrapped}
        closeOnClick
        onCheckedChange={(next) => onBlock(editor, id, "longLines", wrapLines(next), "alone")}
      >
        {WRAP_LINES}
      </MenuCheckboxItem>
    );
  }
  if (!isPicture) return null;
  return (
    <MenuSub label="Align" icon={AlignCenter}>
      {ALIGNS.map(({ align, label, icon }) => (
        <MenuItem
          key={align}
          icon={icon}
          onClick={() => onBlock(editor, id, "align", alignPictures(align), "alone")}
        >
          {label}
        </MenuItem>
      ))}
    </MenuSub>
  );
}

/**
 * What can be done with a block as a whole. Every entry is also a key, or a drag of the handle. The
 * block is known by its id, and found again when an entry is chosen.
 */
export function BlockMenuItems({ editor, id }: { editor: Editor; id: string }) {
  const { isText, isCallout, isTable, isPicture } = useBlockKind(editor, id);
  const mod = modKeys();
  return (
    <>
      {isTable && <TableMenuItems editor={editor} id={id} />}
      {isText && (
        <MenuSub label="Turn into" icon={Repeat2}>
          {TEXT_CHOICES.map(({ id: choice, label, look, make }) => (
            <MenuItem
              key={choice}
              icon={BLOCK_LOOKS[look].icon}
              onClick={() => {
                if (make.is === "text")
                  onBlock(editor, id, "turnInto", turnInto(make.target), "alone");
              }}
            >
              {label}
            </MenuItem>
          ))}
        </MenuSub>
      )}
      {isCallout && (
        <MenuSub label="Colour" icon={Palette}>
          {COLOURS.map((color) => (
            <MenuItem
              key={color}
              onClick={() => onBlock(editor, id, "blockColour", paint(color), "alone")}
            >
              {colourName(color)}
            </MenuItem>
          ))}
        </MenuSub>
      )}
      <LookItems editor={editor} id={id} />
      {(isText || isCallout || isPicture) && <MenuSeparator />}
      <MenuItem
        icon={Copy}
        shortcut={`${mod.shown} D`}
        aria-keyshortcuts={`${mod.named}+D`}
        onClick={() => onBlock(editor, id, "duplicate", duplicateBlocks)}
      >
        Duplicate
      </MenuItem>
      <MenuItem
        icon={ArrowUp}
        shortcut={`${mod.shown} Shift ↑`}
        aria-keyshortcuts={`${mod.named}+Shift+ArrowUp`}
        onClick={() => onBlock(editor, id, "moveUp", moveUp)}
      >
        Move up
      </MenuItem>
      <MenuItem
        icon={ArrowDown}
        shortcut={`${mod.shown} Shift ↓`}
        aria-keyshortcuts={`${mod.named}+Shift+ArrowDown`}
        onClick={() => onBlock(editor, id, "moveDown", moveDown)}
      >
        Move down
      </MenuItem>
      <MenuSeparator />
      <MenuItem
        icon={Trash2}
        tone="danger"
        shortcut="Del"
        aria-keyshortcuts="Delete"
        onClick={() => onBlock(editor, id, "delete", deleteChosen)}
      >
        Delete
      </MenuItem>
    </>
  );
}
