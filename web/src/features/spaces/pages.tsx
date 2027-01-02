import { useQuery } from "@tanstack/react-query";
import { Layers, Plus } from "lucide-react";
import { useState, type ReactNode } from "react";

import { meaningQuery } from "@/api/meaning";
import { makesSpaces, spaceMeans, whoMakesSpaces } from "@/api/spaces";
import type { Space, SpaceId, UserId, WorkspaceRole } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { ExportMenu } from "@/features/export";
import {
  atLeast,
  Confirm,
  Failures,
  ListSection,
  RowMenu,
  RowTitle,
  SettingsPage,
  type Column,
} from "@/features/settings";
import { atLeastLevel, isOutOfDate, levelNames, OutOfDate } from "@/features/sharing";
import { Button, Icon, MenuItem } from "@/ui";

import { SpaceAccessDialog } from "./space-access";
import { NewSpaceDialog, RenameSpaceDialog, SpaceIconDialog } from "./space-forms";
import { useDeleteSpace, useSpaceMove, useSpaces } from "./use-spaces";

type Action = "access" | "rename" | "icon" | "up" | "down" | "export" | "delete";

type Asking =
  | { kind: "nothing" }
  | { kind: "create" }
  | { kind: Extract<Action, "access" | "rename" | "icon" | "delete">; space: SpaceId };

const nothing: Asking = { kind: "nothing" };

/**
 * What a space is, under its name. A private space is opened by its owner alone for as long as
 * they are a member: nobody can share it, and it is taken over only once its owner has left or is
 * a guest. So "only you" is said to an owner who is neither.
 */
function kindOf({ kind }: Space, me: UserId, role: WorkspaceRole): string {
  switch (kind.kind) {
    case "team":
      return "Team space";
    case "private":
      if (kind.owner === null) return "A private space whose owner has left the workspace.";
      if (kind.owner !== me) return "A private space whose owner is a guest now.";
      return role === "guest"
        ? "Your private space from before you were a guest. An admin may have taken it over."
        : "Your private space. Only you can open it, and it keeps its name.";
  }
}

/** The team spaces before and after `space`, which a move names. Private spaces have no order. */
function neighbours(space: Space, spaces: readonly Space[]) {
  const team = spaces.filter(({ kind }) => kind.kind === "team");
  const at = team.findIndex(({ id }) => id === space.id);
  return { before: team[at - 1], after: team[at + 1] };
}

/**
 * What can be done with a space, in the order of its menu. Reading who can open it, and taking
 * its pages along as files, is for everybody but guests, who have pages and no spaces. Everything
 * else needs full access, and a private space keeps its name, its one person and its place.
 */
function actionsFor(space: Space, spaces: readonly Space[], role: WorkspaceRole): Action[] {
  const isTeam = space.kind.kind === "team";
  const isMember = atLeast(role, "member");
  const read: Action[] = isTeam && isMember ? ["access"] : [];
  const out: Action[] = isMember ? ["export"] : [];
  if (!atLeastLevel(space.level, "full")) return [...read, ...out];
  // A private space keeps its name, its one person and its place. One that nobody owns any more
  // can go, once it is empty.
  if (space.kind.kind === "private")
    return space.kind.owner === null ? ["icon", ...out, "delete"] : ["icon", ...out];
  const { before, after } = neighbours(space, spaces);
  const moves: Action[] = [...(before ? ["up" as const] : []), ...(after ? ["down" as const] : [])];
  return [...read, "rename", "icon", ...moves, ...out, "delete"];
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

/** What a space is, and that a model of somebody else does not read its pages where one reads the others. */
function useAboutSpace(): (space: Space) => string {
  const me = useMe();
  const { id, role } = useWorkspace();
  const { data: meaning } = useQuery(meaningQuery(id));
  const goesOut = meaning?.destination != null;
  return (space) => {
    const kind = kindOf(space, me.user_id, role);
    if (!goesOut || space.assistant === "open") return kind;
    return `${kind.replace(/\.?$/, ".")} It is closed to the assistant, so search finds words only in it.`;
  };
}

/** The spaces of a workspace that the reader can open, and what they may do with each. */
export function SpacesPage() {
  const workspace = useWorkspace();
  const spaces = useSpaces();
  const change = useSpaceMove();
  const remove = useDeleteSpace();
  const [asking, setAsking] = useState<Asking>(nothing);
  const close = () => setAsking(nothing);
  const all = spaces.data ?? [];
  // The space a dialog is about, as the list has it now. Gone from the list, its dialog goes too.
  const asked = "space" in asking ? all.find(({ id }) => id === asking.space) : undefined;

  const move = (space: Space, to: "before" | "after") => {
    const neighbour = neighbours(space, all)[to];
    if (neighbour === undefined) return;
    change.mutate({
      space,
      edit: to === "before" ? { before_space_id: neighbour.id } : { after_space_id: neighbour.id },
    });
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
    export: (space) => <ExportMenu key="export" exported={{ what: "space", space: space.id }} />,
    delete: (space) => (
      <MenuItem key="delete" tone="danger" onClick={ask("delete", space)}>
        Delete…
      </MenuItem>
    ),
  };

  const aboutSpace = useAboutSpace();
  const columns: Column<Space>[] = [
    {
      id: "name",
      header: "Space",
      cell: (space) => (
        <span className="flex min-w-0 items-center gap-3">
          <Tile space={space} />
          <RowTitle title={space.name} detail={aboutSpace(space)} />
        </span>
      ),
    },
    { id: "level", header: "You", cell: (space) => levelNames[space.level] },
  ];
  const mayCreate = makesSpaces[workspace.role];

  return (
    <SettingsPage
      title="Spaces"
      description={`${spaceMeans(workspace.name)} ${
        mayCreate ? "" : whoMakesSpaces(workspace.name)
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
      <OutOfDate query={spaces} what="The list of spaces" />
      <Failures of={change.failures} />
      <ListSection
        query={spaces}
        what="the spaces"
        caption={`Spaces of ${workspace.name}`}
        columns={columns}
        rowKey={(space) => space.id}
        actions={(space) => {
          // Nothing is changed on the strength of a list that may be out of date.
          const actions = isOutOfDate(spaces) ? [] : actionsFor(space, all, workspace.role);
          return (
            actions.length > 0 && (
              <RowMenu subject={space.name} busy={change.pending(space.id)}>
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
          change={remove}
          input={asked}
          onClose={close}
        />
      )}
    </SettingsPage>
  );
}
