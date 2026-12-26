import { SettingsPage } from "@/features/settings";

import { DevicesSection } from "./device-list";
import { AccountFrame } from "./frame";
import { PasswordSection } from "./password";

/**
 * How the person signs in, and where they are signed in. Each topic is a `Section`. The sign-in
 * methods of single sign-on belong between the two, and an account without a password leaves
 * `PasswordSection` out.
 */
export function SecurityPage() {
  return (
    <AccountFrame>
      <SettingsPage title="Security">
        <PasswordSection />
        <DevicesSection />
      </SettingsPage>
    </AccountFrame>
  );
}
