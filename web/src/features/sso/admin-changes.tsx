import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";

import type { PasswordSignIn, ProviderChanges, ProviderName } from "@/api/types";
import { Section, When } from "@/features/settings";
import { textLink } from "@/lib/auth-page";
import { Callout } from "@/ui";

import { Accounts } from "./accounts-table";
import { useScim } from "./use-scim";

type WithinMinutes = Extract<ProviderChanges, { count: "within_minutes" }>;

const code = (text: string) => <code className="font-mono text-code">{text}</code>;

/** How to have changes count sooner, for a server that does not ask again. */
function AtSignIn({ provider }: { provider: ProviderName }) {
  return (
    <p>
      Who is in which group, and what somebody is called, is looked at when they sign in through{" "}
      {provider}, and not before. To have changes count within minutes, let this server ask again:
      add {code("offline_access")} to {code("ZETTEL_OIDC_SCOPES")}, allow it at {provider}, and
      start the server again. docs/authentik.md says how.
    </p>
  );
}

function WithoutSecretKey({ provider }: { provider: ProviderName }) {
  return (
    <Callout tone="warn" title={`Changes at ${provider} count only at the next sign-in`}>
      This server is set up to ask {provider} again, and has no place for what it would ask with:
      set {code("ZETTEL_SECRET_KEY")}, and start the server again.
    </Callout>
  );
}

/**
 * Whether the provider sends a list of its people that fits accounts here. Whoever is on it and has connected their account
 * is suspended by it at once, whether this server can ask about them or not.
 */
function useList(): boolean {
  const access = useScim().data?.access ?? null;
  return access !== null && access.known > 0;
}

const asks = (people: number) => (people === 1 ? "1 person" : `${people} people`);

/** Whom nobody can ask about, which has two reasons: they have not signed in since, or nobody can. */
function Others({ people, others, provider }: WithinMinutes & { provider: ProviderName }) {
  const list = useList();
  if (others.length === 0) return null;
  return (
    <>
      <Callout
        tone="warn"
        title={
          people === 0
            ? "This server cannot ask about anybody yet"
            : `This server cannot ask about ${asks(others.length)}`
        }
      >
        They have to sign in through {provider} once. Until then their groups count as they were at
        their last sign-in, and deactivating them ends only the sessions that began at {provider}.
        {list &&
          ` That does not matter for whoever is on the list that ${provider} sends: with them it counts at once.`}
        {people === 0 && (
          <>
            {" "}
            If somebody has signed in since this was turned on, look at {provider}: it has to allow
            the scope {code("offline_access")} and the grant type “Refresh Token”.
          </>
        )}
      </Callout>
      <Accounts accounts={others} />
    </>
  );
}

function Asked(props: WithinMinutes & { provider: ProviderName }) {
  const { people, heard_at: heardAt, trouble, provider } = props;
  return (
    <>
      <p>
        This server asks {provider} about {asks(people)} every few minutes. Who joins or leaves a
        group, has another name or is deactivated there has that here soon after, also in sessions
        that are open.
        {heardAt !== null && (
          <>
            {" "}
            It last heard something <When at={heardAt} form="relative" />.
          </>
        )}
      </p>
      {trouble !== null && (
        <Callout tone="danger" title={`${provider} cannot be asked right now`}>
          <p className="mt-0.5">This server says: {trouble}</p>
          <p className="mt-1.5 text-ink-muted">Nobody loses anything because of that.</p>
        </Callout>
      )}
      <Others {...props} />
    </>
  );
}

function explain(changes: ProviderChanges, provider: ProviderName): ReactNode {
  switch (changes.count) {
    case "at_sign_in":
      return <AtSignIn provider={provider} />;
    case "without_secret_key":
      return <WithoutSecretKey provider={provider} />;
    case "within_minutes":
      return <Asked {...changes} provider={provider} />;
  }
}

/** When something that changes at the provider counts here. */
export function Changes({
  changes,
  provider,
}: {
  changes: ProviderChanges;
  provider: ProviderName;
}) {
  return (
    <Section title={`Changes at ${provider}`}>
      <div className="grid max-w-[64ch] gap-4 text-base text-pretty">
        {explain(changes, provider)}
      </div>
    </Section>
  );
}

/** What deactivating somebody at the provider leaves running here, by whose password works. */
const stillRunning = {
  everyone:
    "It does not end sessions that began with a password, it does not stop them signing in with a password, and it does not stop their API tokens.",
  admins:
    "It does not stop their API tokens, and an admin of this server can still sign in with a password and keeps the sessions that began with one.",
} as const satisfies Record<PasswordSignIn, string>;

interface LeavingProps {
  password: PasswordSignIn;
  provider: ProviderName;
  changes: ProviderChanges;
}

/** For whom deactivating them at the provider ends nothing more than the sessions from there. */
function whoGoesOn(changes: ProviderChanges, list: boolean, provider: ProviderName): string | null {
  const isAsked = changes.count === "within_minutes" && changes.trouble === null;
  if (!isAsked) return list ? "whoever is not connected or not on the list" : null;
  if (changes.others.length === 0) return "whoever is not connected";
  return list
    ? `whoever is not connected, or is listed under “Changes at ${provider}” and not on the list`
    : `whoever is not connected, or is listed under “Changes at ${provider}”`;
}

/**
 * Always there, whatever else this server hears: an account that nobody has connected is nobody's at the provider, and no
 * list and no number on this page has it.
 */
function NotEnough({ password, provider, changes }: LeavingProps) {
  const who = whoGoesOn(changes, useList(), provider);
  const isInTrouble = changes.count === "within_minutes" && changes.trouble !== null;
  const enough = `deactivating them in ${provider} is not enough`;
  const whose = who === null ? enough : `for ${who}, ${enough}`;
  const title = isInTrouble ? `Right now, ${whose}` : whose;
  return (
    <Callout tone="warn" title={title.charAt(0).toUpperCase() + title.slice(1)}>
      {isInTrouble && `This server cannot ask ${provider} at the moment. `}
      Deactivating someone in {provider} ends the sessions they began there, within seconds.{" "}
      {stillRunning[password]} Disable their account here too: that ends all of it.
    </Callout>
  );
}

/** Whether deactivating somebody at the provider is enough, or an admin has to do more here. */
export function Leaving(props: LeavingProps) {
  const { provider, changes } = props;
  const list = useList();
  return (
    <Section title="When somebody leaves">
      <div className="grid max-w-[64ch] gap-3">
        {list && (
          <p className="text-base text-pretty">
            Whoever is on the list that {provider} sends and has connected their account has it
            suspended as soon as it says that they are not active, with every session, their
            password and their API tokens. Only when it says so about many at once, this page asks
            you first.
          </p>
        )}
        {changes.count === "within_minutes" && (
          <>
            <p className="text-base text-pretty">
              Deactivate them in {provider}. If they have connected their account, the sessions that
              they began there end within seconds, and all else within minutes: every other session,
              what they have open, their password and their API tokens. Their account is disabled
              here, and enabled again when {provider} lets them in once more. Only the last admin of
              this server keeps their account, so that somebody can still get in. To end everything
              at once, disable the account here.
            </p>
            <p className="text-base text-pretty">
              Then look at the list under “Changes at {provider}”
              {list && ", if they are not on the one that the provider sends"}. Whoever is still on
              it was not found to be gone by asking, and keeps what they have until you disable
              their account here. That can happen to somebody who has no session at {provider} any
              more, if nobody else had signed in before them.
            </p>
          </>
        )}
        <NotEnough {...props} />
        <p className="text-sm">
          <Link to="/admin/users" className={textLink}>
            Disable an account under Users
          </Link>
        </p>
      </div>
    </Section>
  );
}
