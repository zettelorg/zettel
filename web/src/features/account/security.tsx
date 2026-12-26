import type { PasswordState } from "@/api/types";
import { SettingsPage } from "@/features/settings";
import { SignInMethodsPanel } from "@/features/sso";

import { DevicesSection } from "./device-list";
import { AccountFrame } from "./frame";
import { PasswordSection } from "./password";
import { useSignInWays } from "./use-security";

/** Whether there is a password to change. An account made through a provider may have none. */
const changeable: Record<PasswordState, boolean> = { set: true, not_set: false };

/** How the person signs in, and where they are signed in. Each topic is a `Section`. */
export function SecurityPage() {
  const ways = useSignInWays();
  // Shown unless the server says there is none: when it cannot be asked, most accounts have one.
  const hasPassword = ways.data === undefined ? ways.isError : changeable[ways.data.password];
  return (
    <AccountFrame>
      <SettingsPage title="Security">
        {hasPassword && <PasswordSection />}
        <SignInMethodsPanel />
        <DevicesSection />
      </SettingsPage>
    </AccountFrame>
  );
}
