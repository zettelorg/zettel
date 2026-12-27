import type { ReactNode } from "react";

import type {
  GroupRule,
  InviteRole,
  NewAccounts,
  PasswordSignIn,
  ProviderName,
  SsoSettings,
} from "@/api/types";

interface RuleProps {
  /** The setting behind the rule, as it is written in the server's environment. */
  setting?: string;
  children: ReactNode;
}

/** One rule: what it means for people, and the setting that would change it. */
function Rule({ setting, children }: RuleProps) {
  return (
    <li className="py-3">
      <p className="max-w-[64ch] text-base text-pretty">{children}</p>
      {setting !== undefined && (
        <code className="mt-1 block font-mono text-xs break-all text-ink-muted">{setting}</code>
      )}
    </li>
  );
}

/** What a rule does not do, and what to do about it: the part an admin learns the hard way. */
function Aside({ children }: { children: ReactNode }) {
  return <span className="mt-1 block text-sm text-ink-muted">{children}</span>;
}

const inDays = (days: number) => (days === 1 ? "1 day" : `${days} days`);

/** A name somebody chose, in a sentence of ours. */
function Name({ children }: { children: string }) {
  return <strong className="font-semibold wrap-anywhere">{children}</strong>;
}

const newAccounts = {
  invited: (provider) =>
    `Only people with an invite get an account. Somebody who signs in through ${provider} without one is told to ask for an invite.`,
  anyone: (provider) =>
    `Everyone who can sign in through ${provider} gets an account here the first time they do.`,
} as const satisfies Record<NewAccounts, (provider: ProviderName) => string>;

const passwords = {
  everyone: (provider) =>
    `Everyone who has a password can sign in with it, as well as through ${provider}.`,
  admins: (provider) =>
    `Only admins of this server can sign in with a password. Everyone else has to use ${provider}. The sign-in page does not show the password form: admins open /login?password for it.`,
} as const satisfies Record<PasswordSignIn, (provider: ProviderName) => string>;

const asRole = {
  admin: "an admin",
  member: "a member",
  guest: "a guest",
} as const satisfies Record<InviteRole, string>;

/** `*` in the place of a group: everyone who signs in. */
const everyone = "*";

function JoinRule({
  rule: { group, workspace, role },
  provider,
}: {
  rule: GroupRule;
  provider: ProviderName;
}) {
  const where = (
    <>
      the workspace <Name>{workspace}</Name> as {asRole[role]}
    </>
  );
  return group === everyone ? (
    <>
      Everyone who signs in through {provider} joins {where}.
    </>
  ) : (
    <>
      Members of the group <Name>{group}</Name> join {where}.
    </>
  );
}

/** The setting as it would be written: `family=smith-family:member, *=wiki:guest`. */
function workspacesSetting(rules: readonly GroupRule[]): string {
  const written = rules.map(({ group, workspace, role }) => `${group}=${workspace}:${role}`);
  return `ZETTEL_OIDC_WORKSPACES=${written.join(", ")}`;
}

function WorkspaceRules({
  rules,
  provider,
}: {
  rules: readonly GroupRule[];
  provider: ProviderName;
}) {
  if (rules.length === 0) {
    return <Rule>No group at {provider} adds anyone to a workspace.</Rule>;
  }
  return (
    <Rule setting={workspacesSetting(rules)}>
      {rules.map((rule) => (
        <span key={`${rule.group} ${rule.workspace}`} className="block">
          <JoinRule rule={rule} provider={provider} />
        </span>
      ))}
      <Aside>
        To take somebody out of a workspace, take them out of both. Leaving the group alone removes
        nobody from a workspace, and somebody removed only from the workspace joins again at their
        next sign-in.
      </Aside>
    </Rule>
  );
}

export interface RulesProps {
  settings: SsoSettings;
  password: PasswordSignIn;
}

/**
 * How the server is set to treat people who sign in through a provider, as sentences. Each names
 * its setting, because this page changes nothing: the settings are read when the server starts.
 */
export function Rules({ settings, password }: RulesProps) {
  const { name, admin_group: adminGroup, session_days: days } = settings;
  return (
    <ul className="divide-y divide-line border-t border-line">
      <Rule setting={`ZETTEL_OIDC_NEW_ACCOUNTS=${settings.new_accounts}`}>
        {newAccounts[settings.new_accounts](name)}
      </Rule>
      <Rule setting={`ZETTEL_PASSWORD_SIGN_IN=${password}`}>{passwords[password](name)}</Rule>
      {adminGroup === null ? (
        <Rule>No group at {name} makes anyone an admin of this server.</Rule>
      ) : (
        <Rule setting={`ZETTEL_OIDC_ADMIN_GROUP=${adminGroup}`}>
          Members of the group <Name>{adminGroup}</Name> are admins of this server while they are
          signed in through {name}.
          <Aside>
            Somebody taken out of the group stays an admin in a session that is open, until they
            next sign in through {name}: {inDays(days)} at most. To end it at once, also remove
            their admin role under Users.
          </Aside>
        </Rule>
      )}
      <WorkspaceRules rules={settings.workspaces} provider={name} />
      <Rule setting={`ZETTEL_OIDC_SESSION_DAYS=${days}`}>
        A session that began at {name} ends after {inDays(days)}. Signing in again takes one click.
      </Rule>
      <Rule>
        While {name} is down, a password still works at{" "}
        <code className="font-mono text-code">/login?password</code>. That address never sends
        anyone to {name}.
      </Rule>
    </ul>
  );
}
