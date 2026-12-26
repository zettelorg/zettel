import type { PageId, ParentRef } from "@/api/types";
import { Dialog } from "@/ui";

import { UNTITLED } from "./names";
import { PagePicker } from "./PagePicker";
import { useTree } from "./tree";
import { useTreeActions } from "./use-tree-actions";

export interface MoveDialogProps {
  page: PageId;
  /** The person chose where the page goes, and the move is on its way. */
  onMoved: (parent: ParentRef) => void;
  onClose: () => void;
}

/**
 * "Move to…": the keyboard's way to put a page into any other page or space, as dragging does
 * for the pointer. The page becomes the last one there.
 */
export function MoveDialog({ page, onMoved, onClose }: MoveDialogProps) {
  const state = useTree();
  const { move } = useTreeActions();
  const title = state.status === "ready" ? (state.tree.byId.get(page)?.title ?? "") : "";
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={`Move “${title === "" ? UNTITLED : title}” to`}
      description="Choose the space or the page to put it in."
    >
      <PagePicker
        exclude={page}
        onPick={(parent) => {
          move.mutate({ page, parent, order: { to: "last" } });
          onMoved(parent);
          onClose();
        }}
      />
    </Dialog>
  );
}
