import { useMe } from "@/app/session";
import { NameForm, SettingsPage } from "@/features/settings";

import { DeletionSection } from "./deletion";
import { AccountFrame } from "./frame";
import { InstallSection } from "./install";
import { useRenameMe } from "./use-profile";

/** The person's name, which others see, the address they sign in with, Zettel as an app, and the account's end. */
export function ProfilePage() {
  const me = useMe();
  const rename = useRenameMe();
  return (
    <AccountFrame>
      <SettingsPage title="Profile">
        <NameForm
          label="Name"
          about="my-name"
          current={me.display_name}
          description="What other people see next to your pages and comments, in every workspace."
          save={rename}
        />
        <dl className="mt-8 max-w-md text-sm">
          <dt className="font-medium text-ink">Email address</dt>
          <dd className="mt-1 text-base break-words">{me.email}</dd>
          <dd className="mt-1 text-xs text-ink-muted">
            You sign in with this address. It cannot be changed.
          </dd>
        </dl>
        <div className="mt-8">
          <InstallSection />
          <DeletionSection />
        </div>
      </SettingsPage>
    </AccountFrame>
  );
}
