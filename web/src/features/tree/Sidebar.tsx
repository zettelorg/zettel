import { Plus } from "lucide-react";
import { lazy, useEffect, useSyncExternalStore } from "react";

import type { Space, UserId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { Icon, sidebarRow } from "@/ui";

import { AccessChangeConfirm } from "./AccessChangeConfirm";
import { parentKey } from "./model";
import { MoveDialog } from "./MoveDialog";
import { canEdit, isOwnSpace } from "./names";
import { PageTree } from "./PageTree";
import { useSpaces } from "./places";
import { useLive, useTree } from "./tree";
import { useTreeActions } from "./use-tree-actions";
import { unfolding } from "./use-tree-commands";
import { useTreeUi, type TreeUi } from "./use-tree-ui";

// The dialog is another feature's, and that feature reads the spaces from this one: it is fetched
// when somebody first asks who a page is shared with.
const SharingDialog = lazy(async () => ({
  default: (await import("@/features/sharing")).SharingDialog,
}));

/** Where a page goes that was asked for without a place: the person's own space, if they have one. */
function homeFor(spaces: readonly Space[], me: UserId): Space | undefined {
  const writable = spaces.filter(({ level }) => canEdit[level]);
  return writable.find((space) => isOwnSpace(space, me)) ?? writable[0];
}

/** "New page", above the tree. It is not there for a reader who may write nowhere. */
function NewPage() {
  const home = homeFor(useSpaces() ?? [], useMe().user_id);
  const { create } = useTreeActions();
  if (home === undefined) return null;
  const parent = { in: "space", space_id: home.id } as const;
  return (
    <button
      type="button"
      className={sidebarRow}
      // The second click of a double click was meant for the same page, not for another one.
      onClick={(event) => {
        if (event.detail <= 1) create.mutate({ parent, order: { to: "last" } });
      }}
    >
      <Icon icon={Plus} />
      <span className="min-w-0 flex-1 truncate">New page</span>
    </button>
  );
}

/**
 * Asks before a move that changes who can open the page, and sends it when the person agrees.
 * One question at a time, the oldest first: each names its own page, and its answer moves that
 * page and no other.
 */
function MoveConsent() {
  const { asking } = useLive();
  const [asked] = useSyncExternalStore(asking.subscribe, asking.get);
  const state = useTree();
  const { accept } = useTreeActions();
  // A page that is gone cannot be moved any more: its question goes with it, unasked.
  const gone = asked !== undefined && state.status === "ready" && !state.tree.byId.has(asked.page);
  useEffect(() => {
    if (gone) asking.set(asking.get().filter((one) => one !== asked));
  }, [gone, asking, asked]);
  if (asked === undefined || gone) return null;
  const title = state.status === "ready" ? (state.tree.byId.get(asked.page)?.title ?? "") : "";
  return (
    <AccessChangeConfirm
      // A new dialog for the next question, with nothing left of the last one.
      key={`${asked.page} ${parentKey(asked.parent)}`}
      action="move"
      title={title}
      destination={asked.parent}
      onConfirm={() => accept(asked)}
      onClose={() => asking.set(asking.get().filter((one) => one !== asked))}
    />
  );
}

/** "Move to…" for the page that was asked about. Focus goes back to its row, wherever it is then. */
function Moving({ ui }: { ui: TreeUi }) {
  const page = ui.moving;
  if (page === null) return null;
  const close = () => {
    ui.move(null);
    // Once the dialog has let go of focus.
    requestAnimationFrame(() => ui.take(parentKey({ in: "page", page_id: page })));
  };
  return (
    <MoveDialog page={page} onMoved={(parent) => ui.unfold(unfolding(parent))} onClose={close} />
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
