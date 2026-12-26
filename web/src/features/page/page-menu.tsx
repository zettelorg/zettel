import { Copy, CornerUpRight, Ellipsis, Link2, Star, StarOff, Trash2 } from "lucide-react";
import { useState } from "react";

import type { PageNode } from "@/api/types";
import { PagePicker } from "@/features/tree";
import { Dialog, IconButton, Menu, MenuItem, MenuSeparator, MenuSub } from "@/ui";

import { called, shownName } from "./names";
import type { PageMenuState } from "./use-page-menu";

function FavoriteItem({ favorite }: Pick<PageMenuState, "favorite">) {
  const { is, change } = favorite;
  // Until the list is there, nobody knows which of the two to offer.
  if (is === undefined) return null;
  return (
    <MenuItem icon={is ? StarOff : Star} onClick={() => change.mutate(!is)}>
      {is ? "Remove from favourites" : "Add to favourites"}
    </MenuItem>
  );
}

function DuplicateItem({ menu }: { menu: PageMenuState }) {
  if (!menu.mayCopy) return null;
  if (!menu.hasSubpages) {
    return (
      <MenuItem icon={Copy} onClick={() => menu.duplicate("none")}>
        Duplicate
      </MenuItem>
    );
  }
  return (
    <MenuSub icon={Copy} label="Duplicate">
      <MenuItem onClick={() => menu.duplicate("all")}>With the pages inside</MenuItem>
      <MenuItem onClick={() => menu.duplicate("none")}>This page only</MenuItem>
    </MenuSub>
  );
}

interface MoveToProps {
  node: PageNode;
  move: PageMenuState["move"];
  onClose: () => void;
}

/**
 * Picks where the page goes. It becomes the last one there. When that changes who can open it,
 * the tree asks before it moves anything.
 */
function MoveTo({ node, move, onClose }: MoveToProps) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={<span className="wrap-anywhere">Move {called(node)} to</span>}
      description="Choose the space or the page to put it in."
    >
      <PagePicker
        exclude={node.id}
        onPick={(parent) => {
          move.mutate({ page: node.id, parent, order: { to: "last" } });
          onClose();
        }}
      />
    </Dialog>
  );
}

/**
 * What can be done with the page on the screen, behind one button in the top bar. A reader who
 * may not change the page still gets its link and their favourites.
 */
export function PageMenu({ node, menu }: { node: PageNode; menu: PageMenuState }) {
  const [moving, setMoving] = useState(false);
  return (
    <>
      <Menu
        align="end"
        trigger={<IconButton icon={Ellipsis} label={`More for ${shownName(node.title)}`} />}
      >
        <FavoriteItem favorite={menu.favorite} />
        <MenuItem icon={Link2} onClick={menu.copyLink}>
          Copy link
        </MenuItem>
        <DuplicateItem menu={menu} />
        {menu.mayEdit && (
          <>
            <MenuItem icon={CornerUpRight} onClick={() => setMoving(true)}>
              Move to…
            </MenuItem>
            <MenuSeparator />
            <MenuItem icon={Trash2} tone="danger" onClick={menu.trash}>
              Move to trash
            </MenuItem>
          </>
        )}
      </Menu>
      {moving && <MoveTo node={node} move={menu.move} onClose={() => setMoving(false)} />}
    </>
  );
}
