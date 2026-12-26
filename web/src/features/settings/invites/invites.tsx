import { MailPlus, Plus } from "lucide-react";
import { useState, type ReactNode } from "react";

import { errorCode } from "@/api/errors";
import type { Invite, InviteGrant, InviteStatus } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Badge, Button, FormError, Icon, MenuItem, type BadgeTone } from "@/ui";

import { Only } from "../only";
import { Confirm } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { SettingsPage } from "../shared/frame";
import { ListSection } from "../shared/list";
import { said } from "../shared/refusals";
import { roleNames } from "../shared/roles";
import { RowMenu, RowTitle } from "../shared/row";
import { SecretDialog, type Secret } from "../shared/secret";
import { formatDate, When } from "../shared/time";
import { NewInviteDialog } from "./new-invite";
import {
  renewRefusals,
  revokeRefusals,
  useInvites,
  useRenewLink,
  useRevokeInvite,
} from "./use-invites";

type State = InviteStatus["status"];

/** What can still be done with an invite. */
type Action = "renew" | "revoke" | "remove";

const states: Record<State, { label: string; tone: BadgeTone; actions: readonly Action[] }> = {
  pending: { label: "Pending", tone: "neutral", actions: ["renew", "revoke"] },
  expired: { label: "Expired", tone: "warn", actions: ["remove"] },
  accepted: { label: "Accepted", tone: "ok", actions: [] },
};

type Asking =
  | { kind: "nothing" }
  | { kind: "create" }
  | { kind: "renew"; invite: Invite }
  | { kind: "revoke"; invite: Invite };

const nothing: Asking = { kind: "nothing" };

/** What the invite gives. This list holds only invites to the workspace, never to a single page. */
function grantName(grant: InviteGrant): string {
  switch (grant.kind) {
    case "workspace":
      return roleNames[grant.role];
    case "page":
      return "Guest";
  }
}

/** How an invite is called in a sentence: by its note, when it has one. */
function called(invite: Invite): string {
  return invite.label === "" ? "this invite" : `“${invite.label}”`;
}

function StateDetail({ invite }: { invite: Invite }) {
  const { status } = invite;
  switch (status.status) {
    case "pending":
      return (
        <>
          works until <When at={invite.expires_at} form="date" />
        </>
      );
    case "expired":
      return (
        <>
          ran out on <When at={invite.expires_at} form="date" />
        </>
      );
    case "accepted":
      return (
        <>
          by {status.by?.display_name ?? "an account that was deleted"},{" "}
          <When at={status.at} form="date" />
        </>
      );
  }
}

const columns: Column<Invite>[] = [
  {
    id: "note",
    header: "Note",
    cell: (invite) => (
      <RowTitle
        title={invite.label === "" ? <span className="text-ink-muted">No note</span> : invite.label}
        detail={
          <>
            {grantName(invite.grant)} · <StateDetail invite={invite} />
          </>
        }
      />
    ),
  },
  {
    id: "state",
    header: "State",
    cell: (invite) => {
      const { label, tone } = states[invite.status.status];
      return <Badge tone={tone}>{label}</Badge>;
    },
  },
  {
    id: "made",
    header: "Made",
    show: "wide",
    cell: (invite) => <When at={invite.created_at} form="date" />,
  },
];

interface ConfirmProps {
  invite: Invite;
  onClose: () => void;
}

function RenewDialog({ invite, onShow, onClose }: ConfirmProps & { onShow: (s: Secret) => void }) {
  const renew = useRenewLink(onShow);
  return (
    <Confirm
      tone="default"
      title={`Make a new link for ${called(invite)}?`}
      description={`The link you gave out before stops working at once. The invite still ends on ${formatDate(invite.expires_at)}, and from now on it counts as made by you.`}
      confirmLabel="Make new link"
      onConfirm={() => renew.mutateAsync(invite.id)}
      refusals={renewRefusals}
      onClose={onClose}
    />
  );
}

function RevokeDialog({ invite, onClose }: ConfirmProps) {
  const revoke = useRevokeInvite();
  return (
    <Confirm
      tone="danger"
      title={invite.label === "" ? "Revoke this invite?" : `Revoke the invite ${called(invite)}?`}
      description="Its link stops working at once. This cannot be undone: to invite the person after all, make a new invite."
      confirmLabel="Revoke invite"
      onConfirm={() => revoke.mutateAsync(invite.id)}
      refusals={revokeRefusals}
      onClose={onClose}
    />
  );
}

function Invites() {
  const workspace = useWorkspace();
  const invites = useInvites();
  const remove = useRevokeInvite();
  const [asking, setAsking] = useState<Asking>(nothing);
  // The one place a link is kept, until its dialog is closed.
  const [secret, setSecret] = useState<Secret | null>(null);
  const close = () => setAsking(nothing);
  // The form goes the moment its link is there: the link's dialog must not open over it.
  const showNew = (link: Secret) => {
    setSecret(link);
    close();
  };

  const items: Record<Action, (invite: Invite) => ReactNode> = {
    renew: (invite) => (
      <MenuItem key="renew" onClick={() => setAsking({ kind: "renew", invite })}>
        Make a new link…
      </MenuItem>
    ),
    revoke: (invite) => (
      <MenuItem key="revoke" tone="danger" onClick={() => setAsking({ kind: "revoke", invite })}>
        Revoke…
      </MenuItem>
    ),
    remove: (invite) => (
      <MenuItem key="remove" onClick={() => remove.mutate(invite.id)}>
        Remove from the list
      </MenuItem>
    ),
  };

  const newInvite = (
    <Button
      variant="primary"
      iconStart={<Icon icon={Plus} />}
      onClick={() => setAsking({ kind: "create" })}
    >
      New invite
    </Button>
  );

  return (
    <SettingsPage
      title="Invites"
      description={`Links that let someone join ${workspace.name}. An invite stops working when the person who made it is no longer an admin here.`}
      action={newInvite}
    >
      {/* Gone already is what was wanted: the list, asked again, shows it. */}
      {remove.isError && errorCode(remove.error) !== "not_found" && (
        <FormError className="mb-4">
          The invite was not removed. {said(remove.error, revokeRefusals)}
        </FormError>
      )}
      <ListSection
        query={invites}
        what="the invites"
        caption={`Invites to ${workspace.name}`}
        columns={columns}
        rowKey={(invite) => invite.id}
        actions={(invite) => {
          const { actions } = states[invite.status.status];
          return (
            actions.length > 0 && (
              <RowMenu subject={called(invite)}>
                {actions.map((action) => items[action](invite))}
              </RowMenu>
            )
          );
        }}
        empty={{
          icon: MailPlus,
          title: "No invites yet",
          description: `An invite is a link that lets one person join ${workspace.name} with the role you choose. Accepted ones stay here for 30 days.`,
        }}
      />
      {asking.kind === "create" && <NewInviteDialog onCreated={showNew} onClose={close} />}
      {asking.kind === "renew" && (
        <RenewDialog invite={asking.invite} onShow={setSecret} onClose={close} />
      )}
      {asking.kind === "revoke" && <RevokeDialog invite={asking.invite} onClose={close} />}
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </SettingsPage>
  );
}

/** The open and recent invites of a workspace, for its admins and owners. */
export function InvitesPage() {
  return (
    <Only
      page="invites"
      title="Invites"
      what="its invites"
      next="Ask one of them to invite the person for you."
    >
      <Invites />
    </Only>
  );
}
