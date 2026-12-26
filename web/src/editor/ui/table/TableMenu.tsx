import type { Editor } from "@tiptap/core";
import { Table } from "lucide-react";

import { MenuCheckboxItem, MenuItem, MenuSeparator, MenuSub } from "@/ui";

import { hasHeaderRow, runTableAction, TABLE_ACTIONS } from "./actions";

/**
 * Rows, columns and the header of the table with the caret, as entries of the block's menu. The
 * menu opens with Ctrl and /, so a table is changed without a mouse.
 */
export function TableMenuItems({ editor, index }: { editor: Editor; index: number }) {
  return (
    <>
      <MenuSub label="Table" icon={Table}>
        {TABLE_ACTIONS.map((action) =>
          action.id === "headerRow" ? (
            <MenuCheckboxItem
              key={action.id}
              checked={hasHeaderRow(editor.state.doc.maybeChild(index))}
              onCheckedChange={() => runTableAction(editor, action, index)}
            >
              {action.label}
            </MenuCheckboxItem>
          ) : (
            <MenuItem
              key={action.id}
              icon={action.icon}
              tone={action.isDanger ? "danger" : "default"}
              onClick={() => runTableAction(editor, action, index)}
            >
              {action.label}
            </MenuItem>
          ),
        )}
      </MenuSub>
      <MenuSeparator />
    </>
  );
}
