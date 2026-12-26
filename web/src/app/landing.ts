import type { Me, WorkspaceSummary } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

const lastWorkspace = "last-workspace";

/** Makes `/` lead to this workspace from now on. */
export function rememberWorkspace({ slug }: WorkspaceSummary): void {
  writeStored(lastWorkspace, slug);
}

/** The workspace used last if the person is still in it, else their first one, if they have any. */
export function homeWorkspace({ workspaces }: Me): WorkspaceSummary | undefined {
  const last = readStored(lastWorkspace);
  return workspaces.find(({ slug }) => slug === last) ?? workspaces[0];
}

/** Where `/` leads: to that workspace, or to the page for someone who is in none. */
export function landing(me: Me) {
  const workspace = homeWorkspace(me);
  return workspace === undefined
    ? ({ to: "/no-workspace" } as const)
    : ({ to: "/w/$slug", params: { slug: workspace.slug } } as const);
}
