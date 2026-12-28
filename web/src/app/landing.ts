import type { Me, WorkspaceSummary } from "@/api/types";
import { onErase } from "@/lib/erasers";
import { isInstalled } from "@/lib/installed";
import { LocalPath } from "@/lib/local-path";
import { readStored, writeStored } from "@/lib/storage";

const lastWorkspace = "last-workspace";
const lastPlace = "last-place";

/** Makes `/` lead to this workspace from now on. */
export function rememberWorkspace({ slug }: WorkspaceSummary): void {
  writeStored(lastWorkspace, slug);
}

/**
 * Whether the shell has shown a screen since this window was opened. Until then `/` is what the
 * icon of the installed app opens. After that somebody asks for the start itself, as a screen that
 * failed does, and the place that was left may be that very screen.
 */
let underWay = false;

function forget(): void {
  underWay = false;
  onErase(forget);
}

onErase(forget);

/**
 * Notes the screen that the shell shows, for the installed app: its icon always opens `/`, and
 * nobody can type an address there. In a browser nothing is kept, since `/` is what was asked for.
 */
export function rememberPlace(href: string): void {
  underWay = true;
  if (isInstalled()) writeStored(lastPlace, href);
}

/** The workspace used last if the person is still in it, else their first one, if they have any. */
export function homeWorkspace({ workspaces }: Me): WorkspaceSummary | undefined {
  const last = readStored(lastWorkspace);
  return workspaces.find(({ slug }) => slug === last) ?? workspaces[0];
}

/**
 * Where the installed app was last, for when it is opened, if that can still be opened: `null` in a
 * browser, once the app is under way, for a screen that leads here again, and for a workspace the
 * person has left.
 */
export function placeLeft({ workspaces }: Me): LocalPath | null {
  if (underWay || !isInstalled()) return null;
  const place = LocalPath.read(readStored(lastPlace));
  if (place === null) return null;
  const [, area, slug] = place.href.split(/[/?#]/);
  if (area === "w") return workspaces.some((one) => one.slug === slug) ? place : null;
  return area === "account" ? place : null;
}

/**
 * Where `/` leads: to that workspace, or to the page for someone who is in none. The installed
 * app is opened at `placeLeft` when there is one.
 */
export function landing(me: Me) {
  const workspace = homeWorkspace(me);
  return workspace === undefined
    ? ({ to: "/no-workspace" } as const)
    : ({ to: "/w/$slug", params: { slug: workspace.slug } } as const);
}
