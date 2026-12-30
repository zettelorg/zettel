import type { ReactNode } from "react";

import type {
  GroupFill,
  GroupRule,
  NewAccounts,
  PasswordSignIn,
  ProviderChanges,
  ProviderName,
  SsoSettings,
} from "@/api/types";

import { FillRule, JoinRule, Name } from "./rule-words";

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

/** The setting as it would be written: `family=smith-family:member:follow, *=wiki:guest`. */
function workspacesSetting(rules: readonly GroupRule[]): string {
  const written = rules.map(
    ({ group, workspace, role, effect }) =>
      `${group}=${workspace}:${role}${effect === "follow" ? ":follow" : ""}`,
  );
  return `ZETTEL_OIDC_WORKSPACES=${written.join(", ")}`;
}

/** When the groups of somebody are looked at. */
const looked = {
  at_sign_in: "when somebody signs in, not before",
  without_secret_key: "when somebody signs in, not before",
  within_minutes: "when somebody signs in, and every few minutes from then on",
} as const satisfies Record<ProviderChanges["count"], string>;

/** When somebody is back who was removed from the workspace, and is still in the group. */
const back = {
  at_sign_in: "at their next sign-in",
  without_secret_key: "at their next sign-in",
  within_minutes: "within minutes",
} as const satisfies Record<ProviderChanges["count"], string>;

interface RulesOf<Rule> {
  rules: readonly Rule[];
  provider: ProviderName;
  /** See `looked`. */
  when: string;
}

interface JoinRulesProps extends RulesOf<GroupRule> {
  /** See `back`. */
  isBack: string;
}

function WorkspaceRules({ rules, provider, when, isBack }: JoinRulesProps) {
  if (rules.length === 0) {
    return (
      <Rule>These settings let nobody into a workspace because of a group at {provider}.</Rule>
    );
  }
  return (
    <Rule setting={workspacesSetting(rules)}>
      {rules.map((rule) => (
        <span key={`${rule.group} ${rule.workspace}`} className="block">
          <JoinRule rule={rule} provider={provider} />
        </span>
      ))}
      {rules.some(({ effect }) => effect === "follow") && (
        <Aside>
          The groups are looked at {when}. Whoever is in the group no more loses what the rule gave
          them then, unless {provider} names no group of theirs at all: that takes nothing away.
          What somebody in the workspace gave them stays.
        </Aside>
      )}
      {rules.some(({ effect }) => effect === "add") && (
        <Aside>
          A rule without <code className="font-mono text-code">:follow</code> removes nobody. To
          take somebody out of the workspace, take them out of both: somebody removed only from the
          workspace joins again {isBack}. It changes no role either.
        </Aside>
      )}
    </Rule>
  );
}

function FillRules({ rules, provider, when }: RulesOf<GroupFill>) {
  if (rules.length === 0) return null;
  const written = rules.map(({ group, workspace, fills }) => `${group}=${workspace}:${fills}`);
  return (
    <Rule setting={`ZETTEL_OIDC_GROUPS=${written.join(", ")}`}>
      {rules.map((rule) => (
        <span key={`${rule.group} ${rule.workspace} ${rule.fills}`} className="block">
          <FillRule rule={rule} provider={provider} />
        </span>
      ))}
      <Aside>
        Somebody has to make such a group first. From then on nobody can be put in by hand. The
        groups at {provider} are looked at {when}. Whoever was in the group before the rule stays,
        until somebody takes them out in the workspace.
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
 * its setting, because nothing here is changed on this page: the settings are read when the
 * server starts. The rules that are set in the browser are in `browser-rules.tsx`.
 */
export function Rules({ settings, password }: RulesProps) {
  const { name, admin_group: adminGroup, session_days: days } = settings;
  const when = looked[settings.changes.count];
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
            {settings.changes.count === "within_minutes" ? (
              <>
                Somebody taken out of the group is an admin no more within minutes. If this server
                cannot ask {name} about them, they stay one in a session that is open, until they
                next sign in through {name}: {inDays(days)} at most.
              </>
            ) : (
              <>
                Somebody taken out of the group stays an admin in a session that is open, until they
                next sign in through {name}: {inDays(days)} at most.
              </>
            )}{" "}
            To end it at once, also remove their admin role under Users.
          </Aside>
        </Rule>
      )}
      <WorkspaceRules
        rules={settings.workspaces}
        provider={name}
        when={when}
        isBack={back[settings.changes.count]}
      />
      <FillRules rules={settings.groups} provider={name} when={when} />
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
