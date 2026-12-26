import { Plus } from "lucide-react";
import { lazy, useSyncExternalStore } from "react";

import type { Space, UserId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { Icon } from "@/ui";

import { AccessChangeConfirm } from "./AccessChangeConfirm";
import { parentKey } from "./model";
import { MoveDialog } from "./MoveDialog";
import { canEdit, isOwnSpace } from "./names";
import { PageTree } from "./PageTree";
import { useSpaces } from "./places";
import { useLive, useTree } from "./tree";
import { useTreeActions } from "./use-tree-actions";
import { useTreeUi } from "./use-tree-ui";

// The dialog is another feature's, and that feature reads the spaces from this one: it is fetched
// when somebody first asks who a page is shared with.
const SharingDialog = lazy(async () => ({
  default: (await import("@/features/sharing")).SharingDialog,
}));

/** A row of the sidebar's own lists, as the shell draws its links. */
const sidebarRow =
  "flex h-row w-full min-w-0 shrink-0 items-center gap-2 rounded-sm px-1.5 text-left text-ink-muted hover:bg-hover hover:text-ink";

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
      onClick={() => create.mutate({ parent, order: { to: "last" } })}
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
  if (asked === undefined) return null;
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
