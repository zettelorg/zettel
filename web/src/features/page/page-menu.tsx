import {
  Copy,
  CornerUpRight,
  Download,
  Ellipsis,
  Link2,
  Star,
  StarOff,
  TextCursorInput,
  Trash2,
} from "lucide-react";
import { useState } from "react";

import type { PageNode } from "@/api/types";
import { ExportMenu } from "@/features/export";
import { OtherNames } from "@/features/search";
import { PagePicker } from "@/features/tree";
import { Dialog, IconButton, Menu, MenuItem, MenuSeparator, MenuSub } from "@/ui";

import { called } from "./names";
import type { PageMenuState } from "./use-page-menu";

function FavoriteItem({ favorite }: Pick<PageMenuState, "favorite">) {
  const { is, toggle } = favorite;
  // Until the list is there, nobody knows which of the two to offer.
  if (is === undefined) return null;
  return (
    <MenuItem icon={is ? StarOff : Star} onClick={toggle}>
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
 * What else the page is called: shown to everybody who can read it, changed by who may edit it.
 * The field belongs to search, whose code every screen of a workspace has with the switcher.
 * Asked for only when the dialog opens, it would cut the first load of the app into more pieces.
 */
function OtherNamesDialog({ node, onClose }: { node: PageNode; onClose: () => void }) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={<span className="wrap-anywhere">What else {called(node)} is called</span>}
    >
      <OtherNames page={node} />
    </Dialog>
  );
}

/**
 * What can be done with the page on the screen, behind one button in the top bar. A reader who
 * may not change the page still gets its link, their favourites, and the page as files.
 */
export function PageMenu({ node, menu }: { node: PageNode; menu: PageMenuState }) {
  const [moving, setMoving] = useState(false);
  const [naming, setNaming] = useState(false);
  // A reader has nothing to do there unless the page has such names to read.
  const hasNames = menu.mayEdit || node.other_names.length > 0;
  return (
    <>
      <Menu align="end" trigger={<IconButton icon={Ellipsis} label="Page actions" />}>
        <FavoriteItem favorite={menu.favorite} />
        <MenuItem icon={Link2} onClick={menu.copyLink}>
          Copy link
        </MenuItem>
        <DuplicateItem menu={menu} />
        <ExportMenu icon={Download} exported={{ what: "page", page: node.id }} />
        {hasNames && (
          <MenuItem icon={TextCursorInput} onClick={() => setNaming(true)}>
            Other names…
          </MenuItem>
        )}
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
      {naming && <OtherNamesDialog node={node} onClose={() => setNaming(false)} />}
    </>
  );
}
