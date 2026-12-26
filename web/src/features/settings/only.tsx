import type { ReactNode } from "react";

import type { WorkspaceRole } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Callout } from "@/ui";

import { leastRole, type PageName } from "./access";
import { SettingsPage } from "./shared/frame";
import { atLeast } from "./shared/roles";

/** Who is kept out when a page needs each role, as the start of a sentence about `what`. */
const keptOut: Record<WorkspaceRole, (workspace: string, what: string) => string> = {
  guest: (workspace, what) => `You cannot see ${what} of ${workspace}.`,
  member: (workspace, what) => `Guests of ${workspace} cannot see ${what}.`,
  admin: (workspace, what) => `Only admins and owners of ${workspace} can see ${what}.`,
  owner: (workspace, what) => `Only owners of ${workspace} can see ${what}.`,
};

export interface OnlyProps {
  /** Which page this is: `leastRole` says who may open it. */
  page: PageName;
  title: string;
  /** What the page shows, as it reads after "can see": "its invites". */
  what: string;
  /** What someone who is kept out can do instead. */
  next: string;
  /** The page. It is not rendered, and so asks the server nothing, for anyone else. */
  children: ReactNode;
}

/**
 * A page for some roles only. Anyone else reads who may open it and what to do instead. The
 * server refuses them anyway; this saves the request and a bare refusal.
 */
export function Only({ page, title, what, next, children }: OnlyProps) {
  const workspace = useWorkspace();
  const needs = leastRole[page];
  if (atLeast(workspace.role, needs)) return children;
  return (
    <SettingsPage title={title}>
      <Callout className="max-w-[64ch]">
        {keptOut[needs](workspace.name, what)} {next}
      </Callout>
    </SettingsPage>
  );
}
