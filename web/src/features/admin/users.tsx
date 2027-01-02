import { Users } from "lucide-react";
import { useState } from "react";

import type { AdminUser, UserChange } from "@/api/types";
import { useMe } from "@/app/session";
import {
  Confirm,
  ListSection,
  RowMenu,
  RowTitle,
  SecretDialog,
  SettingsPage,
  When,
  type Column,
  type Confirmable,
  type Question,
  type Secret,
} from "@/features/settings";
import { Badge, Button, Callout, MenuItem } from "@/ui";

import { changes, changesFor, resetQuestion, roles, standing, type Whose } from "./changes";
import { DeleteUserDialog } from "./delete-user";
import { AdminFrame } from "./frame";
import { useChangeUser, useResetLink, useUsers, type AccountChange } from "./use-users";

/** What the page is asking the admin to confirm. */
type Asking =
  | { kind: "nothing" }
  | { kind: "change"; user: AdminUser; change: UserChange; question: Question }
  | { kind: "reset"; user: AdminUser }
  | { kind: "delete"; user: AdminUser };

const nothing: Asking = { kind: "nothing" };

function UserBadges({ user, own }: { user: AdminUser; own: boolean }) {
  const role = roles[user.instance_role].badge;
  const status = standing(user.account);
  return (
    <>
      {own && <Badge tone="neutral">You</Badge>}
      {role !== null && <Badge tone="neutral">{role}</Badge>}
      {status !== null && <Badge tone="warn">{status}</Badge>}
    </>
  );
}

function AllUsers() {
  const me = useMe();
  const users = useUsers();
  const change = useChangeUser();
  const [asking, setAsking] = useState<Asking>(nothing);
  // The one place a reset link is kept, until its dialog is closed.
  const [secret, setSecret] = useState<Secret | null>(null);
  const reset = useResetLink(setSecret);
  const close = () => setAsking(nothing);
  const whose = (user: AdminUser): Whose => (user.id === me.user_id ? "own" : "other");

  // The account that was enabled last, for the offer that goes with it, until something else is asked.
  const [enabled, setEnabled] = useState<AdminUser | null>(null);
  const ask = (asked: Asking) => {
    setEnabled(null);
    setAsking(asked);
  };

  const start = (user: AdminUser, wanted: UserChange) => {
    const target = {
      name: user.display_name,
      whose: whose(user),
      role: user.instance_role,
      account: user.account,
    };
    ask({ kind: "change", user, change: wanted, question: changes[wanted].ask(target) });
  };

  /** The change as the dialog makes it, which also notes an account that it enabled. */
  const confirming: Confirmable<AccountChange> = {
    explain: change.explain,
    confirmed: async (input) => {
      const now = await change.confirmed(input);
      if (input.change === "enable") setEnabled(now);
      return now;
    },
  };

  const columns: Column<AdminUser>[] = [
    {
      id: "person",
      header: "Name",
      cell: (user) => (
        <RowTitle
          person={user.display_name}
          title={user.display_name}
          detail={user.email}
          badges={<UserBadges user={user} own={whose(user) === "own"} />}
        />
      ),
    },
    {
      id: "seen",
      header: "Last seen",
      show: "wide",
      cell: (user) =>
        user.last_seen_at === null ? "Never" : <When at={user.last_seen_at} form="relative" />,
    },
    {
      id: "created",
      header: "Since",
      show: "wide",
      cell: (user) => <When at={user.created_at} form="date" />,
    },
  ];

  return (
    <SettingsPage
      title="Users"
      description="Everyone with an account on this server, whatever workspaces they are in. To add someone, invite them to a workspace."
    >
      {enabled !== null && (
        <Callout
          tone="ok"
          className="mb-4"
          action={
            <Button size="sm" onClick={() => ask({ kind: "reset", user: enabled })}>
              Make a reset link…
            </Button>
          }
        >
          The account of {enabled.display_name} is enabled. They were signed out everywhere and have
          to sign in again. If they do not know their password any more, make them a reset link.
        </Callout>
      )}
      <ListSection
        query={users}
        what="the accounts"
        caption="Accounts on this server"
        columns={columns}
        rowKey={(user) => user.id}
        actions={(user) => (
          <RowMenu subject={user.display_name} busy={change.pending(user.id)}>
            <MenuItem onClick={() => ask({ kind: "reset", user })}>Make a reset link…</MenuItem>
            {changesFor(user, whose(user)).map((wanted) => (
              <MenuItem
                key={wanted}
                tone={wanted === "disable" ? "danger" : "default"}
                onClick={() => start(user, wanted)}
              >
                {changes[wanted].item}
              </MenuItem>
            ))}
            {whose(user) === "other" && (
              <MenuItem tone="danger" onClick={() => ask({ kind: "delete", user })}>
                Delete account…
              </MenuItem>
            )}
          </RowMenu>
        )}
        empty={{ icon: Users, title: "No accounts yet" }}
      />
      {asking.kind === "change" && (
        <Confirm
          {...asking.question}
          change={confirming}
          input={{ user: asking.user, change: asking.change }}
          onClose={close}
        />
      )}
      {asking.kind === "reset" && (
        <Confirm
          {...resetQuestion(asking.user.display_name, asking.user.account.status)}
          change={reset}
          input={asking.user}
          onClose={close}
        />
      )}
      {asking.kind === "delete" && <DeleteUserDialog user={asking.user} onClose={close} />}
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </SettingsPage>
  );
}

/** Every account on the server, for its admins: disable, enable, admin role, reset link, delete. */
export function UsersPage() {
  return (
    <AdminFrame>
      <AllUsers />
    </AdminFrame>
  );
}
