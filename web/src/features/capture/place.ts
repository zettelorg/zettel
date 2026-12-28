import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { parseId } from "@/api/boundary";
import { errorMessage } from "@/api/errors";
import { ownSpace, spacesQuery } from "@/api/spaces";
import type { SpaceId, UserId, WorkspaceId, WorkspaceSummary } from "@/api/types";
import { lastWorkspace } from "@/lib/last-workspace";
import { readStored, writeStored } from "@/lib/storage";

const NAME = "capture-workspace";

/**
 * The workspace that a note goes to until somebody chooses: the one the last note went to, else
 * the one whose screens were shown last, else the first. Never one that the person has left.
 */
export function keptWorkspace(
  workspaces: readonly WorkspaceSummary[],
): WorkspaceSummary | undefined {
  const kept = parseId("WorkspaceId", readStored(NAME) ?? undefined);
  return workspaces.find(({ id }) => id === kept) ?? lastWorkspace(workspaces);
}

/** Notes where notes go from now on. It is erased with the person's data when they sign out. */
export function keepWorkspace(workspace: WorkspaceId): void {
  writeStored(NAME, workspace);
}

/** Where a note goes in a workspace: into the private space of the person, if they have one there. */
export type Place =
  /** The server has not said yet which spaces there are. A note that is saved now waits for it. */
  | { is: "asking" }
  | { is: "there"; space: SpaceId }
  /** The person has no private space there, as a guest has none. */
  | { is: "none"; why: string }
  /** The server could not be asked. Saving asks again. */
  | { is: "unknown"; why: string };

/** Why somebody has no private space in a workspace, as far as their role says. */
function whyNone({ name, role }: WorkspaceSummary): string {
  return role === "guest"
    ? `You are a guest in ${name}, and a guest has no private space. An admin of ${name} can make you a member.`
    : `You have no private space in ${name}, so a note has no place there.`;
}

/** The place of a note in `workspace`, kept current while the screen is shown. */
export function usePlace(workspace: WorkspaceSummary, me: UserId): Place {
  const { data, error } = useQuery(spacesQuery(workspace.id));
  if (data !== undefined) {
    const space = ownSpace(data, me);
    return space === undefined
      ? { is: "none", why: whyNone(workspace) }
      : { is: "there", space: space.id };
  }
  return error === null ? { is: "asking" } : { is: "unknown", why: errorMessage(error) };
}

/**
 * The workspace that a note goes to, of those the person is in, and how to choose another. A
 * workspace that they leave while the screen is shown gives way to the next best.
 */
export function useChosenWorkspace(
  workspaces: readonly [WorkspaceSummary, ...WorkspaceSummary[]],
): [WorkspaceSummary, (id: WorkspaceId) => void] {
  // Read once, as the screen opens: what another window keeps meanwhile moves no note that is
  // being written here.
  const [chosen, setChosen] = useState(() => (keptWorkspace(workspaces) ?? workspaces[0]).id);
  const workspace =
    workspaces.find(({ id }) => id === chosen) ?? keptWorkspace(workspaces) ?? workspaces[0];
  const choose = (id: WorkspaceId) => {
    keepWorkspace(id);
    setChosen(id);
  };
  return [workspace, choose];
}
