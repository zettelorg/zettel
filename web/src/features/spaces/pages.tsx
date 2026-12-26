import { Layers, Plus } from "lucide-react";
import { useState, type ReactNode } from "react";

import type { Space, SpaceId, UserId, WorkspaceRole } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import {
  atLeast,
  Confirm,
  failures,
  ListSection,
  RowMenu,
  RowTitle,
  said,
  SettingsPage,
  type Column,
} from "@/features/settings";
import { atLeastLevel, levelNames } from "@/features/sharing";
import { Button, FormError, Icon, MenuItem } from "@/ui";

import { SpaceAccessDialog } from "./space-access";
import { NewSpaceDialog, RenameSpaceDialog, SpaceIconDialog } from "./space-forms";
import {
  deleteRefusals,
  editRefusals,
  useDeleteSpace,
  useSpaceEdit,
  useSpaces,
} from "./use-spaces";

type Action = "access" | "rename" | "icon" | "up" | "down" | "delete";

type Asking =
  | { kind: "nothing" }
  | { kind: "create" }
  | { kind: Extract<Action, "access" | "rename" | "icon" | "delete">; space: SpaceId };

const nothing: Asking = { kind: "nothing" };

/** What a space is, under its name. */
function kindOf({ kind }: Space, me: UserId): string {
  switch (kind.kind) {
    case "team":
      return "Team space";
    case "private":
      return kind.owner === me
        ? "Your private space. Only you can open it, and it keeps its name."
        : "A private space whose owner has left or is a guest now.";
  }
}

/** The team spaces before and after `space`, which a move names. Private spaces have no order. */
function neighbours(space: Space, spaces: readonly Space[]) {
  const team = spaces.filter(({ kind }) => kind.kind === "team");
  const at = team.findIndex(({ id }) => id === space.id);
  return { before: team[at - 1], after: team[at + 1] };
}

/**
 * What can be done with a space, in the order of its menu. Reading who can open it is for
 * everybody but guests. Everything else needs full access, and a private space keeps its name,
 * its one person and its place.
 */
function actionsFor(space: Space, spaces: readonly Space[], role: WorkspaceRole): Action[] {
  const isTeam = space.kind.kind === "team";
  const read: Action[] = isTeam && atLeast(role, "member") ? ["access"] : [];
  if (!atLeastLevel(space.level, "full")) return read;
  if (!isTeam) return ["icon"];
  const { before, after } = neighbours(space, spaces);
  const moves: Action[] = [...(before ? ["up" as const] : []), ...(after ? ["down" as const] : [])];
  return [...read, "rename", "icon", ...moves, "delete"];
}

function Tile({ space }: { space: Space }) {
  return (
    <span
      aria-hidden="true"
      className="grid size-7 shrink-0 place-items-center rounded-sm bg-accent-soft text-sm font-semibold text-accent-text"
    >
      {space.icon ?? (Array.from(space.name.trim())[0] ?? "").toLocaleUpperCase()}
    </span>
  );
}

/** The spaces of a workspace that the reader can open, and what they may do with each. */
export function SpacesPage() {
  const me = useMe();
  const workspace = useWorkspace();
  const spaces = useSpaces();
  const change = useSpaceEdit();
  const remove = useDeleteSpace();
  const [asking, setAsking] = useState<Asking>(nothing);
  const close = () => setAsking(nothing);
  const all = spaces.data ?? [];
  // The space a dialog is about, as the list has it now. Gone from the list, its dialog goes too.
  const asked = "space" in asking ? all.find(({ id }) => id === asking.space) : undefined;

  const move = (space: Space, to: "before" | "after") => {
    const neighbour = neighbours(space, all)[to];
    if (neighbour === undefined) return;
    change.mutate({ space, edit: { edit: "reorder", order: { to, space_id: neighbour.id } } });
  };
  const ask = (kind: Extract<Asking, { space: SpaceId }>["kind"], space: Space) => () =>
    setAsking({ kind, space: space.id });
  const items: Record<Action, (space: Space) => ReactNode> = {
    access: (space) => (
      <MenuItem key="access" onClick={ask("access", space)}>
        Who can open it…
      </MenuItem>
    ),
    rename: (space) => (
      <MenuItem key="rename" onClick={ask("rename", space)}>
        Rename…
      </MenuItem>
    ),
    icon: (space) => (
      <MenuItem key="icon" onClick={ask("icon", space)}>
        Change icon…
      </MenuItem>
    ),
    up: (space) => (
      <MenuItem key="up" onClick={() => move(space, "before")}>
        Move up
      </MenuItem>
    ),
    down: (space) => (
      <MenuItem key="down" onClick={() => move(space, "after")}>
        Move down
      </MenuItem>
    ),
    delete: (space) => (
      <MenuItem key="delete" tone="danger" onClick={ask("delete", space)}>
        Delete…
      </MenuItem>
    ),
  };

  const columns: Column<Space>[] = [
    {
      id: "name",
      header: "Space",
      cell: (space) => (
        <span className="flex min-w-0 items-center gap-3">
          <Tile space={space} />
          <RowTitle title={space.name} detail={kindOf(space, me.user_id)} />
        </span>
      ),
    },
    { id: "level", header: "You", cell: (space) => levelNames[space.level] },
  ];
  const mayCreate = atLeast(workspace.role, "admin");

  return (
    <SettingsPage
      title="Spaces"
      description={`A space holds pages that are shared the same way: whoever can open the space can open its pages, unless a page is restricted. ${
        mayCreate ? "" : `Admins of ${workspace.name} make new spaces.`
      }`}
      action={
        mayCreate && (
          <Button
            variant="primary"
            iconStart={<Icon icon={Plus} />}
            onClick={() => setAsking({ kind: "create" })}
          >
            New space
          </Button>
        )
      }
    >
      <div className="mb-4 flex flex-col gap-2 empty:hidden">
        {failures(change.attempts).map(([id, error]) => (
          <FormError key={id}>
            “{all.find((space) => space.id === id)?.name ?? "A space"}” was not changed.{" "}
            {said(error, editRefusals)}
          </FormError>
        ))}
      </div>
      <ListSection
        query={spaces}
        what="the spaces"
        caption={`Spaces of ${workspace.name}`}
        columns={columns}
        rowKey={(space) => space.id}
        actions={(space) => {
          const actions = actionsFor(space, all, workspace.role);
          return (
            actions.length > 0 && (
              <RowMenu
                subject={space.name}
                busy={change.attempts.get(space.id)?.status === "pending"}
              >
                {actions.map((action) => items[action](space))}
              </RowMenu>
            )
          );
        }}
        empty={{
          icon: Layers,
          title: "No spaces you can open",
          description: `Spaces hold the pages of ${workspace.name}. When somebody shares a space with you, it shows up here.`,
        }}
      />
      {asking.kind === "create" && <NewSpaceDialog onClose={close} />}
      {asked !== undefined && asking.kind === "access" && (
        <SpaceAccessDialog space={asked} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "rename" && (
        <RenameSpaceDialog space={asked} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "icon" && (
        <SpaceIconDialog space={asked} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "delete" && (
        <Confirm
          tone="danger"
          title={`Delete the space “${asked.name}”?`}
          description="Only a space without pages can be deleted. This cannot be undone."
          confirmLabel="Delete space"
          onConfirm={() => remove.mutateAsync(asked.id)}
          refusals={deleteRefusals(asked.name)}
          onClose={close}
        />
      )}
    </SettingsPage>
  );
}
