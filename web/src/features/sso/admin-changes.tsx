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

const asks = (people: number) => (people === 1 ? "1 person" : `${people} people`);

/** Whom nobody can ask about, which has two reasons: they have not signed in since, or nobody can. */
function Others({ people, others, provider }: WithinMinutes & { provider: ProviderName }) {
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

/** For whom deactivating them at the provider ends nothing more than the sessions from there. */
function NotEnough({ changes, provider }: { changes: WithinMinutes; provider: ProviderName }) {
  const { others, trouble } = changes;
  if (trouble !== null) {
    return (
      <Callout tone="warn" title={`Right now, deactivating them in ${provider} is not enough`}>
        This server cannot ask {provider} at the moment. Until it can, only the sessions that began
        there end. Disable their account here too: that ends all of it.
      </Callout>
    );
  }
  if (others.length === 0) return null;
  return (
    <Callout tone="warn" title={`For some, deactivating them in ${provider} is not enough`}>
      This server cannot ask about whoever is listed under “Changes at {provider}”. Only their
      sessions that began at {provider} end then. Disable their account here too: that ends all of
      it.
    </Callout>
  );
}

interface LeavingProps {
  password: PasswordSignIn;
  provider: ProviderName;
  changes: ProviderChanges;
}

/** Whoever is on the provider's own list is out at once, whether this server can ask about them or not. */
function OnTheList({ provider, unlisted }: { provider: ProviderName; unlisted: number }) {
  return (
    <p className="text-base text-pretty">
      Whoever is on the list that {provider} sends has their account suspended as soon as it says
      that they are not active, with every session, their password and their API tokens.
      {unlisted > 0 && " “People from " + provider + "” says how many are not on it."}
    </p>
  );
}

/** What deactivating does not do, for whoever it is about: everybody, or only those whom no list has. */
function MoreToDo({
  password,
  provider,
  listed,
}: Omit<LeavingProps, "changes"> & { listed: boolean }) {
  const title = listed
    ? `For whoever is not on the list, deactivating them in ${provider} is not enough`
    : `Deactivating them in ${provider} is not enough`;
  return (
    <Callout tone="warn" title={title}>
      Deactivating someone in {provider} ends the sessions they began there, within seconds.{" "}
      {stillRunning[password]} Disable their account here too: that ends all of it.
    </Callout>
  );
}

/** Whether deactivating somebody at the provider is enough, or an admin has to do more here. */
export function Leaving({ password, provider, changes }: LeavingProps) {
  const access = useScim().data?.access ?? null;
  const listed = access !== null && access.known > 0;
  return (
    <Section title="When somebody leaves">
      <div className="grid max-w-[64ch] gap-3">
        {listed && <OnTheList provider={provider} unlisted={access.unlisted} />}
        {changes.count === "within_minutes" ? (
          <>
            <NotEnough changes={changes} provider={provider} />
            <p className="text-base text-pretty">
              Deactivate them in {provider}. The sessions that they began there end within seconds,
              and all else within minutes: every other session, what they have open, their password
              and their API tokens. Their account is disabled here, and enabled again when{" "}
              {provider} lets them in once more. Only the last admin of this server keeps their
              account, so that somebody can still get in. To end everything at once, disable the
              account here.
            </p>
            <p className="text-base text-pretty">
              Then look at the list under “Changes at {provider}”. Whoever is still on it was not
              found to be gone, and keeps what they have until you disable their account here. That
              can happen to somebody who has no session at {provider} any more, if nobody else had
              signed in before them.
            </p>
          </>
        ) : (
          (!listed || access.unlisted > 0) && (
            <MoreToDo password={password} provider={provider} listed={listed} />
          )
        )}
        <p className="text-sm">
          <Link to="/admin/users" className={textLink}>
            Disable an account under Users
          </Link>
        </p>
      </div>
    </Section>
  );
}
