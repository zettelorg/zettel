import type { Editor } from "@tiptap/core";
import { Table } from "lucide-react";

import { MenuCheckboxItem, MenuItem, MenuSeparator, MenuSub } from "@/ui";

import { blockWithId } from "../steps";
import { hasHeaderRow, runTableAction, TABLE_ACTIONS } from "./actions";

/**
 * Rows, columns and the header of a table, as entries of the block's menu. The menu opens from the
 * keyboard as well, so a table is changed without a mouse. The table is known by its id.
 */
export function TableMenuItems({ editor, id }: { editor: Editor; id: string }) {
  return (
    <>
      <MenuSub label="Table" icon={Table}>
        {TABLE_ACTIONS.map((action) =>
          action.id === "headerRow" ? (
            <MenuCheckboxItem
              key={action.id}
              checked={hasHeaderRow(blockWithId(editor, id)?.node ?? null)}
              onCheckedChange={() => runTableAction(editor, action, id)}
            >
              {action.label}
            </MenuCheckboxItem>
          ) : (
            <MenuItem
              key={action.id}
              icon={action.icon}
              tone={action.isDanger ? "danger" : "default"}
              onClick={() => runTableAction(editor, action, id)}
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
