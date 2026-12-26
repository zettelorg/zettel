import type { ReactNode } from "react";

import { SettingsFrame, type FrameItem } from "@/features/settings";

/** The pages about the whole server. A page for single sign-on is listed here once it exists. */
const items: readonly FrameItem[] = [
  { label: "Users", link: { to: "/admin/users" } },
  { label: "Audit log", link: { to: "/admin/audit" } },
];

/** What every page for the server's admins sits in. */
export function AdminFrame({ children }: { children: ReactNode }) {
  return (
    <SettingsFrame area="This server" items={items}>
      {children}
    </SettingsFrame>
  );
}
