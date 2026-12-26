import type { ReactNode } from "react";

import { SettingsFrame, type FrameItem } from "@/features/settings";

const items: readonly FrameItem[] = [
  { label: "Profile", link: { to: "/account/profile" } },
  { label: "Security", link: { to: "/account/security" } },
];

/** What the pages about the person's own account sit in. */
export function AccountFrame({ children }: { children: ReactNode }) {
  return (
    <SettingsFrame area="Your account" items={items}>
      {children}
    </SettingsFrame>
  );
}
