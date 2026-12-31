import type { PageId, ParentRef } from "@/api/types";
import { Dialog } from "@/ui";

import { movesTo } from "./drop-several";
import { countedPages, PLACE_DECIDES, UNTITLED } from "./names";
import { PagePicker } from "./PagePicker";
import { useTree } from "./tree";
import { useTreeActions } from "./use-tree-actions";

export interface MoveDialogProps {
  /** At least one, and none of them below another one. */
  pages: readonly PageId[];
  /** The person chose where they go, and the move is on its way. */
  onMoved: (parent: ParentRef) => void;
  onClose: () => void;
}

/**
 * "Move to…": the keyboard's way to put pages into any other page or space, as dragging does
 * for the pointer. They become the last ones there.
 */
export function MoveDialog({ pages, onMoved, onClose }: MoveDialogProps) {
  const state = useTree();
  const { moveAll } = useTreeActions();
  const [page, ...more] = pages;
  const node = state.status === "ready" && page !== undefined ? state.tree.byId.get(page) : null;
  const title = node?.title ?? "";
  const one = `“${title === "" ? UNTITLED : title}”`;
  const named = more.length > 0 ? countedPages(pages.length) : one;
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={`Move ${named} to`}
      description={`Choose the space or the page to put ${more.length > 0 ? "them" : "it"} in. ${PLACE_DECIDES}`}
    >
      <PagePicker
        exclude={pages}
        onPick={(parent) => {
          moveAll.mutate(movesTo(pages, { parent, order: { to: "last" } }));
          onMoved(parent);
          onClose();
        }}
      />
    </Dialog>
  );
}
