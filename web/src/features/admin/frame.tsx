import type { ReactNode } from "react";

import { SettingsFrame, type FrameItem } from "@/features/settings";

/** The pages about the whole server. */
const items: readonly FrameItem[] = [
  { label: "Users", link: { to: "/admin/users" } },
  { label: "Workspaces", link: { to: "/admin/workspaces" } },
  { label: "Audit log", link: { to: "/admin/audit" } },
  { label: "Single sign-on", link: { to: "/admin/sso" } },
  { label: "Assistant", link: { to: "/admin/assistant" } },
  { label: "Search by meaning", link: { to: "/admin/meaning" } },
];

/** What every page for the server's admins sits in. */
export function AdminFrame({ children }: { children: ReactNode }) {
  return (
    <SettingsFrame area="This server" items={items}>
      {children}
    </SettingsFrame>
  );
}
