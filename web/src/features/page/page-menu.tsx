import {
  Copy,
  CornerUpRight,
  Download,
  Ellipsis,
  History,
  Link2,
  Star,
  StarOff,
  Table2,
  TextCursorInput,
  Trash2,
} from "lucide-react";
import { useMemo, useState } from "react";

import { errorMessage } from "@/api/errors";
import { unknownOutcome } from "@/api/outcome";
import type { PageNode } from "@/api/types";
import { ExportMenu } from "@/features/export";
import { lastEditedBy, preparePageHistory } from "@/features/history";
import { OtherNames } from "@/features/search";
import { countedPages, PagePicker, PLACE_DECIDES } from "@/features/tree";
import {
  AlertDialog,
  Dialog,
  IconButton,
  Menu,
  MenuItem,
  MenuNote,
  MenuSeparator,
  MenuSub,
} from "@/ui";

import { editedMoment } from "./edited";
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
  if (menu.subpages === 0) {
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
  const exclude = useMemo(() => [node.id], [node.id]);
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={<span className="wrap-anywhere">Move {called(node)} to</span>}
      description={`Choose the space or the page to put it in. ${PLACE_DECIDES}`}
    >
      <PagePicker
        exclude={exclude}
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

/** What becomes of a page that turns into a database, said before it does: nothing turns it back. */
function aboutTurning(subpages: number): string {
  const rows =
    subpages === 0
      ? "It gets a table without rows. If there are pages inside it that you cannot open, they become its rows."
      : `${subpages === 1 ? "The page inside it becomes its row" : `The ${countedPages(subpages)} inside it become its rows`}, with everything in ${subpages === 1 ? "it" : "them"}, and no longer stand${subpages === 1 ? "s" : ""} in the sidebar. So does any page inside it that you cannot open.`;
  return `${rows} Its text stays, below the table. This cannot be undone: a database does not turn back into a page. You can only move its rows out again, one by one or several together.`;
}

function TurnDialog({
  node,
  subpages,
  onTurn,
  onClose,
}: {
  node: PageNode;
  subpages: number;
  onTurn: () => Promise<unknown>;
  onClose: () => void;
}) {
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={<span className="wrap-anywhere">Turn {called(node)} into a database?</span>}
      description={aboutTurning(subpages)}
      confirmLabel="Turn into a database"
      failureMessage={(error) =>
        unknownOutcome(error) === null
          ? `The page was not turned into a database. ${errorMessage(error)}`
          : "We don't know if the page is a database now. Close this and look at it."
      }
      onConfirm={() => onTurn().then(onClose)}
    />
  );
}

/**
 * At the foot of the menu, for everybody who can read the page: who last edited it, through what
 * if a program did it, and when. It is no item: there is nothing to choose.
 */
function LastEdited({ node }: { node: PageNode }) {
  return (
    <>
      <MenuSeparator />
      <MenuNote>
        <span className="block wrap-anywhere">{lastEditedBy(node.edited_by)}</span>
        <span className="block">{editedMoment(node)}</span>
      </MenuNote>
    </>
  );
}

export interface PageMenuProps {
  node: PageNode;
  menu: PageMenuState;
  /** Opens the history of the page. Only somebody who may edit it is offered that. */
  onHistory: () => void;
}

/**
 * What can be done with the page on the screen, behind one button in the top bar. A reader who
 * may not change the page still gets its link, their favourites and the page as files, and who
 * last edited it.
 */
export function PageMenu({ node, menu, onHistory }: PageMenuProps) {
  const [moving, setMoving] = useState(false);
  const [naming, setNaming] = useState(false);
  const [turning, setTurning] = useState(false);
  const { turnIntoDatabase } = menu;
  // A reader has nothing to do there unless the page has such names to read.
  const hasNames = menu.mayEdit || node.other_names.length > 0;
  return (
    <>
      <Menu
        align="end"
        trigger={<IconButton icon={Ellipsis} label="Page actions" />}
        onOpenChange={(open) => {
          // Its code is fetched while the menu is read, so the dialog is there when it is chosen.
          if (open && menu.mayEdit) preparePageHistory();
        }}
      >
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
            {turnIntoDatabase !== null && (
              <MenuItem icon={Table2} onClick={() => setTurning(true)}>
                Turn into a database…
              </MenuItem>
            )}
            <MenuItem icon={History} onClick={onHistory}>
              Version history
            </MenuItem>
            <MenuSeparator />
            <MenuItem icon={Trash2} tone="danger" onClick={menu.trash}>
              Move to trash
            </MenuItem>
          </>
        )}
        <LastEdited node={node} />
      </Menu>
      {moving && <MoveTo node={node} move={menu.move} onClose={() => setMoving(false)} />}
      {turning && turnIntoDatabase !== null && (
        <TurnDialog
          node={node}
          subpages={menu.subpages}
          onTurn={turnIntoDatabase}
          onClose={() => setTurning(false)}
        />
      )}
      {naming && <OtherNamesDialog node={node} onClose={() => setNaming(false)} />}
    </>
  );
}
