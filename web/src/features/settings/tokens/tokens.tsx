import { KeyRound, Plus } from "lucide-react";
import { useState } from "react";

import type { ApiToken, Timestamp } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Badge, Button, Icon } from "@/ui";

import { Confirm } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { SettingsPage } from "../shared/frame";
import { ListSection } from "../shared/list";
import { atLeast } from "../shared/roles";
import { RowTitle } from "../shared/row";
import { SecretDialog, type Secret } from "../shared/secret";
import { daysAfter, fromNow, useNow, When } from "../shared/time";
import { NewTokenDialog } from "./new-token";
import { ReachCell, writesByAi } from "./reach";
import { scopes } from "./scopes";
import { revokeRefusals, useRevokeToken, useTokens } from "./use-tokens";

type Asking = { kind: "nothing" } | { kind: "create" } | { kind: "revoke"; token: ApiToken };

const nothing: Asking = { kind: "nothing" };

/** How near a token's end is: past, within the week in which to replace it, or further off. */
type Expiry = "expired" | "soon" | "later";

function expiryOf(token: ApiToken, now: Timestamp): Expiry {
  if (token.expires_at < now) return "expired";
  return token.expires_at < daysAfter(now, 7) ? "soon" : "later";
}

const expiryNotes: Record<Expiry, (token: ApiToken, now: Timestamp) => string | null> = {
  expired: () => "Expired",
  soon: (token, now) => `Ends ${fromNow(token.expires_at, now)}`,
  later: () => null,
};

function ExpiryBadge({ token, now }: { token: ApiToken; now: Timestamp }) {
  const note = expiryNotes[expiryOf(token, now)](token, now);
  return note === null ? null : <Badge tone="warn">{note}</Badge>;
}

function RevokeDialog({ token, onClose }: { token: ApiToken; onClose: () => void }) {
  const revoke = useRevokeToken();
  return (
    <Confirm
      tone="danger"
      title={`Revoke “${token.name}”?`}
      description="Programs that use it stop working at once. This cannot be undone: they need a new token to go on."
      confirmLabel="Revoke token"
      notDone={`“${token.name}” was not revoked.`}
      onConfirm={() => revoke.mutateAsync(token)}
      refusals={revokeRefusals}
      onClose={onClose}
    />
  );
}

/** The viewer's API tokens for this workspace. Everyone has the page; guests cannot add to it. */
export function TokensPage() {
  const workspace = useWorkspace();
  const tokens = useTokens();
  const now = useNow();
  const [asking, setAsking] = useState<Asking>(nothing);
  // The one place a secret is kept, until its dialog is closed.
  const [secret, setSecret] = useState<Secret | null>(null);
  const close = () => setAsking(nothing);
  // The form goes the moment its token is there: the token's dialog must not open over it.
  const showNew = (token: Secret) => {
    setSecret(token);
    close();
  };
  const mayCreate = atLeast(workspace.role, "member");

  const newToken = mayCreate && (
    <Button
      variant="primary"
      iconStart={<Icon icon={Plus} />}
      onClick={() => setAsking({ kind: "create" })}
    >
      New token
    </Button>
  );

  const columns: Column<ApiToken>[] = [
    {
      id: "name",
      header: "Name",
      cell: (token) => (
        <RowTitle
          title={token.name}
          detail={
            <>
              {scopes[token.scope].label} · ends in{" "}
              <span className="font-mono">{token.last_four}</span>
            </>
          }
          badges={
            <>
              <ExpiryBadge token={token} now={now} />
              {writesByAi(token.reach) && <Badge tone="warn">AI may write</Badge>}
            </>
          }
        />
      ),
    },
    {
      id: "where",
      header: "Where",
      show: "wide",
      cell: (token) => <ReachCell reach={token.reach} />,
    },
    {
      id: "used",
      header: "Last used",
      show: "wide",
      cell: (token) =>
        token.last_used_at === null ? "Never" : <When at={token.last_used_at} form="relative" />,
    },
    {
      id: "ends",
      header: "Works until",
      show: "wide",
      cell: (token) => <When at={token.expires_at} form="date" />,
    },
  ];

  return (
    <SettingsPage
      title="API tokens"
      description={
        <>
          Your tokens for {workspace.name}. A token lets a script or a program use this workspace as
          you, and never more than you may. Every token ends.
          {!mayCreate && " Guests cannot make tokens; an admin can make you a member."}
        </>
      }
      action={newToken}
    >
      <ListSection
        query={tokens}
        what="your tokens"
        caption={`Your API tokens for ${workspace.name}`}
        columns={columns}
        rowKey={(token) => token.id}
        actions={(token) => (
          <Button
            aria-label={`Revoke ${token.name}`}
            onClick={() => setAsking({ kind: "revoke", token })}
          >
            Revoke…
          </Button>
        )}
        empty={{
          icon: KeyRound,
          title: "No tokens yet",
          description:
            "Make one when a script or another program should read or write here for you.",
        }}
      />
      {asking.kind === "create" && <NewTokenDialog onCreated={showNew} onClose={close} />}
      {asking.kind === "revoke" && <RevokeDialog token={asking.token} onClose={close} />}
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </SettingsPage>
  );
}
