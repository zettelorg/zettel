import { Plus, Table2 } from "lucide-react";

import { useWorkspace } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { later } from "@/lib/later";
import { Icon, IconButton, NoDialog, sidebarRow, Tooltip } from "@/ui";
import type { PageId } from "@/api/types";

import { parentKey } from "./model";
import { MoveConsent } from "./MoveConsent";
import { MoveDialog } from "./MoveDialog";
import { PageTree } from "./PageTree";
import { useNewPagePlaces } from "./use-new-page";
import { unfolding } from "./use-tree-commands";
import { useTreeUi, type TreeUi } from "./use-tree-ui";

// The dialog is another feature's, and that feature reads the spaces from this one: it is fetched
// when somebody first asks who a page is shared with.
const useSharing = later(() => import("@/features/sharing"));

function SharingDialog(props: { page: PageId; onClose: () => void }) {
  const code = useSharing();
  if (code.is === "here") return <code.parts.SharingDialog {...props} />;
  return code.is === "lost" ? <NoDialog what="Sharing" onClose={props.onClose} /> : null;
}

/** "New page", above the tree. It is not there for a reader who may write nowhere. */
function NewPage() {
  const { home } = useNewPagePlaces(null);
  if (home === null) return null;
  return (
    <div className="flex items-center gap-0.5">
      <div className="min-w-0 flex-1">
        <button
          type="button"
          className={sidebarRow}
          // The second click of a double click was meant for the same page, not for another one.
          onClick={(event) => {
            if (event.detail <= 1) home.make();
          }}
        >
          <Icon icon={Plus} />
          <span className="min-w-0 flex-1 truncate">New page</span>
        </button>
      </div>
      <Tooltip content="New database: a table, a board or a calendar">
        <IconButton
          icon={Table2}
          label="New database"
          onClick={(event) => {
            if (event.detail <= 1) home.makeDatabase();
          }}
        />
      </Tooltip>
    </div>
  );
}

/** "Move to…" for the pages that were asked about. Focus goes to the first one's row, wherever it is then. */
function Moving({ ui }: { ui: TreeUi }) {
  const pages = ui.moving;
  const [page] = pages ?? [];
  if (pages === null || page === undefined) return null;
  const close = () => {
    ui.move(null);
    // Once the dialog has let go of focus.
    requestAnimationFrame(() => ui.take(parentKey({ in: "page", page_id: page })));
  };
  return (
    <MoveDialog pages={pages} onMoved={(parent) => ui.unfold(unfolding(parent))} onClose={close} />
  );
}

/**
 * What the pages put into the sidebar, and the dialogs that belong to it. It stays while the
 * sidebar comes and goes, and so holds what the person did to the tree.
 */
function SidebarOf() {
  const { id } = useWorkspace();
  const ui = useTreeUi(id);
  return (
    <>
      <SidebarSlot place="actions">
        <NewPage />
      </SidebarSlot>
      <SidebarSlot place="tree">
        <PageTree ui={ui} />
      </SidebarSlot>
      <Moving ui={ui} />
      {ui.sharing !== null && <SharingDialog page={ui.sharing} onClose={() => ui.share(null)} />}
      <MoveConsent />
    </>
  );
}

/** The sidebar's part of a workspace. Another workspace starts with nothing opened or focused. */
export function Sidebar() {
  const { id } = useWorkspace();
  return <SidebarOf key={id} />;
}
