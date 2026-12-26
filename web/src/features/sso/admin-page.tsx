import { Link } from "@tanstack/react-router";
import { KeyRound } from "lucide-react";
import type { ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type {
  PasswordSignIn,
  ProviderCheck,
  ProviderName,
  SsoSettings,
  UnlinkedAccount,
} from "@/api/types";
import { PageHeading } from "@/lib/page-heading";
import {
  Badge,
  Button,
  Callout,
  CopyField,
  EmptyState,
  FormError,
  Spinner,
  type BadgeTone,
} from "@/ui";

import { Rules } from "./admin-rules";
import { Section } from "./frame";
import { LoadFailure, textLink } from "./parts";
import { useSsoOverview } from "./use-sso-overview";

function Fact({ label, children }: { label: string; children: string }) {
  return (
    <div>
      <dt className="text-xs text-ink-muted">{label}</dt>
      <dd className="font-mono text-sm break-all">{children}</dd>
    </div>
  );
}

interface ProviderProps {
  settings: SsoSettings;
  password: PasswordSignIn;
  checking: boolean;
  /** Why asking again failed, while what is on the page is still the answer from before. */
  failure: Error | null;
  onCheck: () => void;
}

const standings = {
  // Not "working": only a sign-in shows that, because only a sign-in sends the client secret.
  working: { tone: "ok", label: "Answers" },
  failing: { tone: "danger", label: "Not working" },
} as const satisfies Record<ProviderCheck["state"], { tone: BadgeTone; label: string }>;

/** What the server found when it asked the provider, a moment ago. */
function CheckResult({ check, name }: { check: ProviderCheck; name: ProviderName }) {
  switch (check.state) {
    case "working":
      return (
        <p className="text-base text-pretty">
          This server reached {name} just now and read its settings and signing keys. The client
          secret was not tried: only a sign-in does that. If signing in fails although {name}{" "}
          answers, look at the secret first.
        </p>
      );
    case "failing":
      return (
        <Callout tone="danger" title={`Nobody can sign in through ${name} right now`}>
          <p className="mt-0.5">This server says: {check.reason}</p>
          <p className="mt-1.5 text-ink-muted">
            People who are signed in stay signed in, and passwords work as before.
          </p>
        </Callout>
      );
  }
}

/** Whether the provider answers, and as whom this server knows it. */
function Standing({ settings, checking, failure, onCheck }: Omit<ProviderProps, "password">) {
  const { name, check } = settings;
  const { tone, label } = standings[check.state];
  return (
    <Section title={name} state={<Badge tone={tone}>{label}</Badge>}>
      <div className="grid max-w-[64ch] gap-4">
        <CheckResult check={check} name={name} />
        <dl className="grid gap-3">
          <Fact label="Issuer">{settings.issuer}</Fact>
          <Fact label="Client ID">{settings.client}</Fact>
        </dl>
        <FormError>
          {failure !== null &&
            `Could not ask again. ${errorMessage(failure)} What this page shows is from the last time it worked.`}
        </FormError>
        <div>
          <Button loading={checking} onClick={onCheck}>
            Check again
          </Button>
        </div>
      </div>
    </Section>
  );
}

/** One provider: how it stands, what it has to be told about this server, and the rules. */
function Provider(props: ProviderProps) {
  const { settings, password } = props;
  const { name } = settings;
  return (
    <>
      <Standing {...props} />
      <Section
        title={`Addresses for ${name}`}
        description={`Enter both at ${name}, in the provider it has for this server.`}
      >
        <div className="grid max-w-xl gap-5">
          <CopyField
            label="Redirect URI"
            value={settings.redirect_uri}
            description={`Where ${name} sends people back to once they have signed in.`}
          />
          <CopyField
            label="Back-channel logout URI"
            value={settings.logout_uri}
            description={`Where ${name} tells this server that somebody signed out there, or was deactivated. Their sessions here end within seconds.`}
          />
        </div>
      </Section>
      <Section
        title="Rules"
        description="What happens when somebody signs in. To change a rule, change its setting and start the server again."
      >
        <Rules settings={settings} password={password} />
      </Section>
    </>
  );
}

const people = (count: number) => (count === 1 ? "1 person" : `${count} people`);

interface UnlinkedProps {
  accounts: readonly UnlinkedAccount[];
  password: PasswordSignIn;
  provider: ProviderName;
}

/** What it means for these people that they have no connection, by whose password works. */
const unlinkedNotes = {
  everyone: ({ accounts, provider }) => (
    <p className="max-w-[64ch] text-base text-pretty">
      {people(accounts.length)} {accounts.length === 1 ? "signs" : "sign"} in with a password only.
      They can connect {provider} under Account, Security.
    </p>
  ),
  admins: ({ accounts, provider }) => (
    <Callout
      tone="warn"
      title={`${people(accounts.length)} cannot sign in until they connect ${provider}.`}
      className="max-w-[64ch]"
    >
      Their password is refused, and the sign-in page then offers to connect {provider} with it.
      Tell them, or they will take their password for wrong.
    </Callout>
  ),
} as const satisfies Record<PasswordSignIn, (props: UnlinkedProps) => ReactNode>;

/** Enabled accounts that nobody has connected. Admins made by hand are not among them. */
function Unlinked(props: UnlinkedProps) {
  const { accounts, password, provider } = props;
  const Note = unlinkedNotes[password];
  return (
    <Section
      title="Accounts without a connection"
      description="Admins of this server are not listed: their password always works."
    >
      {accounts.length === 0 ? (
        <p className="max-w-[64ch] text-base text-pretty">
          Everyone who signs in here has connected {provider}.
        </p>
      ) : (
        <div className="grid gap-4">
          <Note {...props} />
          <table className="w-full border-collapse text-sm">
            <thead>
              <tr className="border-b border-line text-left text-xs text-ink-muted">
                <th scope="col" className="h-row pr-4 font-medium">
                  Name
                </th>
                <th scope="col" className="h-row font-medium">
                  Email address
                </th>
              </tr>
            </thead>
            <tbody>
              {accounts.map(({ user_id: id, display_name: name, email }) => (
                <tr key={id} className="border-b border-line">
                  <th scope="row" className="py-2.5 pr-4 text-left font-medium wrap-anywhere">
                    {name}
                  </th>
                  <td className="py-2.5 wrap-anywhere text-ink-muted">{email}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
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

/** The provider decides who may sign in through it, and nothing else about an account here. */
function Leaving({ password, provider }: { password: PasswordSignIn; provider: ProviderName }) {
  return (
    <Section title="When somebody leaves">
      <div className="grid max-w-[64ch] gap-3">
        <Callout tone="warn" title={`Deactivating them in ${provider} is not enough`}>
          Deactivating someone in {provider} ends the sessions they began there, within seconds.{" "}
          {stillRunning[password]} Disable their account here too: that ends all of it.
        </Callout>
        <p className="text-sm">
          <Link to="/admin/users" className={textLink}>
            Disable an account under Users
          </Link>
        </p>
      </div>
    </Section>
  );
}

function Overview() {
  const overview = useSsoOverview();
  if (overview.data === undefined) {
    if (overview.error === null) {
      return (
        <p role="status" className="flex items-center gap-2.5 text-base text-ink-muted">
          <Spinner label={null} />
          Asking the provider whether it answers…
        </p>
      );
    }
    return (
      <LoadFailure
        what="the single sign-on settings"
        error={overview.error}
        retrying={overview.isRefetching}
        onRetry={() => void overview.refetch()}
      />
    );
  }
  const { password, providers, unlinked } = overview.data;
  const [first] = providers;
  if (first === undefined) {
    return (
      <EmptyState
        icon={KeyRound}
        title="Single sign-on is not set up"
        description={
          <>
            People sign in to this server with a password. To add a provider, set{" "}
            <code className="font-mono text-xs">ZETTEL_OIDC_ISSUER</code>,{" "}
            <code className="font-mono text-xs">ZETTEL_OIDC_CLIENT_ID</code> and{" "}
            <code className="font-mono text-xs">ZETTEL_OIDC_CLIENT_SECRET</code> in the server’s
            environment and start it again. The README lists every setting.
          </>
        }
        className="rounded-lg bg-sunken py-12"
      />
    );
  }
  return (
    <>
      {providers.map((settings) => (
        <Provider
          key={settings.key}
          settings={settings}
          password={password}
          checking={overview.isRefetching}
          failure={overview.error}
          onCheck={() => void overview.refetch()}
        />
      ))}
      <Unlinked accounts={unlinked} password={password} provider={first.name} />
      <Leaving password={password} provider={first.name} />
    </>
  );
}

/**
 * Single sign-on for the server's admins, read-only: whether the provider answers, what it has to
 * be told about this server, the rules in words, who has not connected yet, and what deactivating
 * somebody at the provider does not end.
 */
export function SsoAdminPage() {
  return (
    <div className="mx-auto w-full max-w-[62rem] px-gutter pt-6 pb-24 shell:pt-10">
      <header className="max-w-[64ch]">
        <PageHeading title="Single sign-on" />
        <p className="mt-1.5 text-base text-pretty text-ink-muted">
          Signing in through a provider such as authentik. It is set up in the server’s environment
          and read when the server starts, so this page shows it and changes nothing.
        </p>
      </header>
      <div className="mt-7">
        <Overview />
      </div>
    </div>
  );
}
