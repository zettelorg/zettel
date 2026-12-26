import type { PageId } from "@/api/types";
import { Dialog } from "@/ui";

import { parentKey } from "./model";
import { UNTITLED } from "./names";
import { PagePicker } from "./PagePicker";
import { useTree } from "./tree";
import { focusRow } from "./TreeList";
import { useTreeActions } from "./use-tree-actions";

export interface MoveDialogProps {
  page: PageId;
  onClose: () => void;
}

/**
 * "Move to…": the keyboard's way to put a page into any other page or space, as dragging does
 * for the pointer. The page becomes the last one there.
 */
export function MoveDialog({ page, onClose }: MoveDialogProps) {
  const state = useTree();
  const { move } = useTreeActions();
  const title = state.status === "ready" ? (state.tree.byId.get(page)?.title ?? "") : "";
  const close = () => {
    onClose();
    // Back to the row the dialog was opened from, once the dialog has let go of focus.
    requestAnimationFrame(() => focusRow(parentKey({ in: "page", page_id: page })));
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) close();
      }}
      size="sm"
      title={`Move “${title === "" ? UNTITLED : title}” to`}
      description="Choose a space or a page. The page goes to the end of it."
    >
      <PagePicker
        exclude={page}
        onPick={(parent) => {
          move.mutate({ page, parent, order: { to: "last" } });
          close();
        }}
      />
    </Dialog>
  );
}
