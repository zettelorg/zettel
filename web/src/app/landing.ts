import type { Me, WorkspaceSummary } from "@/api/pending";
import { readStored, writeStored } from "@/lib/storage";

const lastWorkspace = "last-workspace";

/** Makes `/` lead to this workspace from now on. */
export function rememberWorkspace({ slug }: WorkspaceSummary): void {
  writeStored(lastWorkspace, slug);
}

/** Where `/` leads: the workspace used last if the person is still in it, else their first one. */
export function landing({ workspaces }: Me) {
  const last = readStored(lastWorkspace);
  const workspace = workspaces.find(({ slug }) => slug === last) ?? workspaces[0];
  return workspace === undefined
    ? ({ to: "/no-workspace" } as const)
    : ({ to: "/w/$slug", params: { slug: workspace.slug } } as const);
}
