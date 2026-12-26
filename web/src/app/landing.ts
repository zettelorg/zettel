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

/**
 * The page to go on to after signing in, from the address bar, so anyone could have written it.
 * `null` unless it is a path in this app other than the login page itself.
 */
export function safeNext(raw: unknown): string | null {
  if (typeof raw !== "string" || !raw.startsWith("/")) return null;
  // Read as the browser will: it takes "/\" and "/<tab>/" for "//", the start of another host.
  const url = new URL(raw, window.location.origin);
  if (url.origin !== window.location.origin || url.pathname === "/login") return null;
  return url.pathname + url.search + url.hash;
}
