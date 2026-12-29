import type { WorkspaceId, WorkspaceSummary } from "@/api/types";
import { Callout } from "@/ui";

import type { Place } from "./place";

export interface WhereProps {
  workspaces: readonly WorkspaceSummary[];
  workspace: WorkspaceSummary;
  choose: (workspace: WorkspaceId) => void;
  /** Nothing can be chosen: a note is on its way, or its page is made already. */
  fixed: boolean;
  place: Place;
}

/** What is in the way of a note in this workspace, in words, or nothing. */
function Trouble({ place, name }: { place: Place; name: string }) {
  switch (place.is) {
    case "asking":
    case "there":
      return null;
    case "none":
      return <Callout tone="warn">{place.why}</Callout>;
    case "unknown":
      return (
        <Callout tone="warn">
          Could not ask where a note goes in {name}. {place.why}
        </Callout>
      );
  }
}

/**
 * The workspaces to choose from, as the list of the system. It is what the app's own list is not:
 * a few bytes for something that most people, who are in one workspace, never see, and drawn
 * above a window that is smaller than the list.
 */
function Workspaces({ workspaces, workspace, choose, fixed }: Omit<WhereProps, "place">) {
  return (
    <select
      aria-label="Workspace"
      className="h-control max-w-full min-w-0 rounded-sm border border-line bg-canvas px-2 text-sm text-ink hover:bg-hover disabled:cursor-not-allowed disabled:opacity-50"
      value={workspace.id}
      disabled={fixed}
      onChange={(event) => {
        const chosen = workspaces.find(({ id }) => id === event.target.value);
        if (chosen !== undefined) choose(chosen.id);
      }}
    >
      {workspaces.map(({ id, name }) => (
        <option key={id} value={id}>
          {name}
        </option>
      ))}
    </select>
  );
}

/**
 * Where the note goes: into the private space of the person, in the one workspace they are in, or
 * in the one they choose. Somebody who has no private space there is told so here.
 */
export function Where({ place, ...chosen }: WhereProps) {
  const { workspaces, workspace } = chosen;
  return (
    <div className="grid gap-2">
      <Trouble place={place} name={workspace.name} />
      {workspaces.length === 1 ? (
        <p className="text-sm text-ink-muted">It goes to your private space.</p>
      ) : (
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm text-ink-muted">
          <span>It goes to your private space in</span>
          <Workspaces {...chosen} />
        </div>
      )}
    </div>
  );
}
