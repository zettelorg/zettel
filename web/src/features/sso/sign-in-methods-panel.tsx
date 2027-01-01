import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import type { Disconnect, PasswordState, ProviderLink } from "@/api/types";
import { Section } from "@/features/settings";
import { AlertDialog, Badge, Button, FormError } from "@/ui";

import { focusStill } from "@/lib/focus";
import { useSignInAddress } from "./address";
import { FailureNotice, failureWords } from "./failures";
import { losses, ownerFirst } from "./gifts";
import { GoOnInBrowser } from "./go-on";
import { lastUsed } from "./last-used";
import { LoadFailure } from "./parts";
import {
  disconnectFailure,
  proofFirst,
  useAccountSignIn,
  useDisconnect,
} from "./use-account-sign-in";
import { useStartSso } from "./use-sign-in-methods";

interface RowProps {
  title: string;
  /** A `Badge` after the title. */
  state?: ReactNode;
  detail: ReactNode;
  /** What can be done about this way in: one button. */
  action?: ReactNode;
  /** Below the row, across its width: what the action failed with. */
  children?: ReactNode;
}

/** One way into the account. */
function Row({ title, state, detail, action, children }: RowProps) {
  const titleId = useId();
  return (
    <li aria-labelledby={titleId} className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
      <div className="min-w-0 flex-1 basis-60">
        <p className="flex items-center gap-2">
          <span id={titleId} className="font-medium text-ink">
            {title}
          </span>
          {state}
        </p>
        <div className="text-sm wrap-anywhere text-ink-muted">{detail}</div>
      </div>
      {action}
      {children}
    </li>
  );
}

const passwords = {
  set: "A password is set.",
  not_set: "No password is set.",
} as const satisfies Record<PasswordState, string>;

/** Why a connection cannot be ended, by whether the account has a password to fall back on. */
const onlyWayIn = {
  not_set:
    "This is the only way into this account, so it cannot be disconnected. Set a password first.",
  set: "This is the only way into this account, so it cannot be disconnected: on this server only admins sign in with a password.",
} as const satisfies Record<PasswordState, string>;

/** Whether the server would end a connection. It keeps the last way into an account. */
const canDisconnect = {
  allowed: true,
  only_way_in: false,
  last_owner: false,
} as const satisfies Record<Disconnect, boolean>;

type Linked = Extract<ProviderLink["link"], { state: "linked" }>;

interface LinkedRowProps {
  provider: ProviderLink;
  link: Linked;
  password: PasswordState;
}

function LinkedRow({ provider: { provider, name }, link, password }: LinkedRowProps) {
  const disconnect = useDisconnect();
  const reasonId = useId();
  // When the page was drawn. It need not tick: the text counts in days.
  const [now] = useState(() => Date.now());
  const stuck = !canDisconnect[link.disconnect];
  const label = `Disconnect ${name}…`;
  const known = link.email === null ? "" : ` (${link.email})`;
  return (
    <Row
      title={name}
      state={<Badge tone="ok">Connected</Badge>}
      detail={
        <>
          <p>{[link.email, lastUsed(link.last_used_at, now)].filter(Boolean).join(" · ")}</p>
          {stuck && (
            <p id={reasonId}>
              {link.disconnect === "last_owner"
                ? ownerFirst(link.gifts, name)
                : onlyWayIn[password]}
            </p>
          )}
        </>
      }
      action={
        stuck ? (
          <Button aria-label={label} aria-describedby={reasonId} disabled focusableWhenDisabled>
            Disconnect…
          </Button>
        ) : (
          <AlertDialog
            trigger={<Button aria-label={label}>Disconnect…</Button>}
            tone="danger"
            title={`Disconnect ${name}?`}
            description={`You will no longer get into this account through ${name}${known}, and you are signed out everywhere else that you signed in through it. From then on you sign in with your password.${losses(link, name)}`}
            confirmLabel="Disconnect"
            onConfirm={() => disconnect.mutateAsync(provider)}
            failureMessage={(error) => disconnectFailure(error, name)}
          />
        )
      }
    />
  );
}

function UnlinkedRow({ provider: { provider, name } }: { provider: ProviderLink }) {
  const sso = useStartSso();
  const { inBrowser } = sso;
  const connect = useRef<HTMLButtonElement>(null);
  const stopped = inBrowser.state === "stopped";
  // "Cancel" is gone, and this button is what there is in its place.
  useEffect(() => {
    if (stopped) focusStill(connect.current);
  }, [stopped]);
  if (inBrowser.state === "waiting") {
    return (
      <li className="py-3">
        <GoOnInBrowser trip={inBrowser} />
      </li>
    );
  }
  return (
    <Row
      title={name}
      detail="Not connected. Connect it to sign in here without your password."
      action={
        <Button
          ref={connect}
          aria-label={`Connect ${name}`}
          loading={sso.busyWith === provider}
          onClick={() => sso.start({ provider, name, purpose: { purpose: "link" }, how: "assign" })}
        >
          Connect
        </Button>
      }
    >
      <FormError className="basis-full">
        {sso.refusal === "reauthenticate" ? proofFirst("Connect") : sso.failure}
      </FormError>
      {stopped && (
        <div className="basis-full">
          <FailureNotice words={failureWords("cancelled")} provider={name} />
        </div>
      )}
    </Row>
  );
}

function ProviderRow({ provider, password }: { provider: ProviderLink; password: PasswordState }) {
  const { link } = provider;
  switch (link.state) {
    case "not_linked":
      return <UnlinkedRow provider={provider} />;
    case "linked":
      return <LinkedRow provider={provider} link={link} password={password} />;
  }
}

const title = "Sign-in methods";

/**
 * The ways into one's own account, for the security page: the password, and each provider with the
 * address it knows the person by, to connect or to disconnect. On a server without a provider
 * there is nothing to choose, and nothing is shown.
 */
export function SignInMethodsPanel() {
  const list = useAccountSignIn();
  const address = useSignInAddress("page");
  if (list.data === undefined) {
    // Nothing while it loads: most servers have no provider, and a heading that came and went
    // would only move the page.
    if (list.error === null) return null;
    return (
      <Section title={title}>
        <LoadFailure
          what="your sign-in methods"
          error={list.error}
          retrying={list.isRefetching}
          onRetry={() => void list.refetch()}
        />
      </Section>
    );
  }
  const { password, providers } = list.data;
  const [first] = providers;
  if (first === undefined) return null;
  return (
    <Section title={title} description="The ways into your account, and what each is connected to.">
      <div className="grid gap-4">
        <FailureNotice words={address.failure} provider={first.name} />
        <ul className="divide-y divide-line border-t border-line">
          <Row title="Password" detail={passwords[password]} />
          {providers.map((provider) => (
            <ProviderRow key={provider.provider} provider={provider} password={password} />
          ))}
        </ul>
      </div>
    </Section>
  );
}
