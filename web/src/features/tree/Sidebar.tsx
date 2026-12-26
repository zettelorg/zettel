import { Plus } from "lucide-react";
import { useSyncExternalStore } from "react";

import { useWorkspace } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { Icon, sidebarRow } from "@/ui";

import { AccessChangeConfirm } from "./AccessChangeConfirm";
import { MoveDialog } from "./MoveDialog";
import { PageTree } from "./PageTree";
import { useLive, useTree } from "./tree";
import { useNewPage } from "./use-new-page";
import { useTreeActions } from "./use-tree-actions";
import { useTreeUi } from "./use-tree-ui";

/** "New page", above the tree. It is not there for a reader who may write nowhere. */
function NewPage() {
  const newPage = useNewPage();
  if (newPage === null) return null;
  return (
    <button type="button" className={sidebarRow} onClick={newPage}>
      <Icon icon={Plus} />
      <span className="min-w-0 flex-1 truncate">New page</span>
    </button>
  );
}

/** Asks before a move that changes who can open the page, and sends it when the person agrees. */
function MoveConsent() {
  const { asking } = useLive();
  const asked = useSyncExternalStore(asking.subscribe, asking.get);
  const state = useTree();
  const { accept } = useTreeActions();
  if (asked === null) return null;
  const title = state.status === "ready" ? (state.tree.byId.get(asked.page)?.title ?? "") : "";
  return (
    <AccessChangeConfirm
      action="move"
      title={title}
      destination={asked.parent}
      onConfirm={() => accept(asked)}
      onClose={() => asking.set(null)}
    />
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
      {ui.moving !== null && <MoveDialog page={ui.moving} onClose={() => ui.move(null)} />}
      <MoveConsent />
    </>
  );
}

/** The sidebar's part of a workspace. Another workspace starts with nothing opened or focused. */
export function Sidebar() {
  const { id } = useWorkspace();
  return <SidebarOf key={id} />;
}
