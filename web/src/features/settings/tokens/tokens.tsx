import { KeyRound, Plus } from "lucide-react";
import { useId, useState } from "react";

import type { ApiToken, Timestamp } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Badge, Button, Dialog, DialogClose, Icon, MenuItem } from "@/ui";

import { Confirm } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { SettingsPage } from "../shared/frame";
import { ListSection } from "../shared/list";
import { atLeast } from "../shared/roles";
import { RowMenu, RowTitle } from "../shared/row";
import { SecretDialog } from "../shared/secret";
import { daysAfter, fromNow, useNow, When } from "../shared/time";
import { ActivitySection } from "./activity";
import { ConnectGuide } from "./connect-guide";
import { NewTokenDialog } from "./new-token";
import { aiNote, ReachCell } from "./reach";
import { scopes } from "./scopes";
import { knownSpaces, useSpaceChoices } from "./use-spaces";
import { useRevokeToken, useTokens, type Made } from "./use-tokens";

type Asking =
  | { kind: "nothing" }
  | { kind: "create" }
  | { kind: "connect"; token: ApiToken }
  | { kind: "revoke"; token: ApiToken };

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

/** The marks of a token, in its row, where they show at every width. */
function Badges({ token, now }: { token: ApiToken; now: Timestamp }) {
  const note = aiNote(token.reach);
  return (
    <>
      <ExpiryBadge token={token} now={now} />
      {note !== null && <Badge>{note}</Badge>}
    </>
  );
}

function RevokeDialog({ token, onClose }: { token: ApiToken; onClose: () => void }) {
  const revoke = useRevokeToken();
  return (
    <Confirm
      tone="danger"
      title={`Revoke “${token.name}”?`}
      description="Programs that use it stop working at once. This cannot be undone: they need a new token to go on."
      confirmLabel="Revoke token"
      change={revoke}
      input={token}
      onClose={onClose}
    />
  );
}

/** The lines to copy once more, for a token that was made before. Its secret is not among them. */
function ConnectDialog({ token, onClose }: { token: ApiToken; onClose: () => void }) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="lg"
      title={`Connect a program with “${token.name}”`}
      description="You need the token itself, which was shown once when you made it. If it is lost, revoke this token and make a new one."
      footer={
        <DialogClose>
          <Button variant="primary">Done</Button>
        </DialogClose>
      }
    >
      <ConnectGuide token={null} of={token} headings={3} />
    </Dialog>
  );
}

/**
 * The viewer's API tokens for this workspace, how to connect a program with one, and what the
 * programs did. Everyone has the page; guests cannot add to it.
 */
export function TokensPage() {
  const workspace = useWorkspace();
  const tokens = useTokens();
  // Asked for with the tokens: where each may go is said by the name of its space.
  const places = useSpaceChoices(false);
  const now = useNow();
  const [asking, setAsking] = useState<Asking>(nothing);
  // The one place a secret is kept, until its dialog is closed.
  const [made, setMade] = useState<Made | null>(null);
  const close = () => setAsking(nothing);
  // The form goes the moment its token is there: the token's dialog must not open over it.
  const showNew = (token: Made) => {
    setMade(token);
    close();
  };
  const mayCreate = atLeast(workspace.role, "member");
  const connectId = useId();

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
          badges={<Badges token={token} now={now} />}
        />
      ),
    },
    {
      id: "where",
      header: "Where",
      show: "wide",
      cell: (token) => <ReachCell reach={token.reach} spaces={knownSpaces(places)} />,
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
          <RowMenu subject={token.name}>
            <MenuItem onClick={() => setAsking({ kind: "connect", token })}>
              Connect a program…
            </MenuItem>
            <MenuItem tone="danger" onClick={() => setAsking({ kind: "revoke", token })}>
              Revoke…
            </MenuItem>
          </RowMenu>
        )}
        empty={{
          icon: KeyRound,
          title: "No tokens yet",
          description:
            "Make one when a script or another program should read or write here for you.",
        }}
      />
      {asking.kind === "create" && <NewTokenDialog onCreated={showNew} onClose={close} />}
      {asking.kind === "connect" && <ConnectDialog token={asking.token} onClose={close} />}
      {asking.kind === "revoke" && <RevokeDialog token={asking.token} onClose={close} />}
      <SecretDialog secret={made?.secret ?? null} onClose={() => setMade(null)}>
        {made !== null && (
          <section aria-labelledby={connectId} className="border-t border-line pt-4">
            <h3 id={connectId} className="mb-3 text-base font-semibold">
              Connect a program
            </h3>
            <ConnectGuide token={made.secret.value} of={made.token} headings={4} />
          </section>
        )}
      </SecretDialog>
      <div className="mt-10">
        <ActivitySection />
      </div>
    </SettingsPage>
  );
}
