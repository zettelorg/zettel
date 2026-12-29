import { readStored, writeStored } from "./storage";

const NAME = "last-workspace";

/** Notes the workspace whose screens are shown: `/` leads to it from now on. */
export function rememberWorkspace({ slug }: { slug: string }): void {
  writeStored(NAME, slug);
}

/** The workspace used last if the person is still in it, else their first one, if they have any. */
export function lastWorkspace<Workspace extends { slug: string }>(
  workspaces: readonly Workspace[],
): Workspace | undefined {
  const last = readStored(NAME);
  return workspaces.find(({ slug }) => slug === last) ?? workspaces[0];
}
