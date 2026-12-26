import { Users } from "lucide-react";
import { useState } from "react";

import type { AdminUser, UserChange } from "@/api/types";
import { useMe } from "@/app/session";
import {
  Confirm,
  failureOf,
  failures,
  ListSection,
  RowMenu,
  RowTitle,
  SecretDialog,
  SettingsPage,
  When,
  type Column,
  type Question,
  type Secret,
} from "@/features/settings";
import { Badge, FormError, MenuItem } from "@/ui";

import { changes, changesFor, resetQuestion, roles, statuses, type Whose } from "./changes";
import { AdminFrame } from "./frame";
import { changeRefusals, resetRefusals, useChangeUser, useResetLink, useUsers } from "./use-users";

/** What the page is asking the admin to confirm. */
type Asking =
  | { kind: "nothing" }
  | { kind: "change"; user: AdminUser; change: UserChange; question: Question }
  | { kind: "reset"; user: AdminUser };

const nothing: Asking = { kind: "nothing" };

function UserBadges({ user, own }: { user: AdminUser; own: boolean }) {
  const role = roles[user.instance_role].badge;
  const status = statuses[user.account.status].badge;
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

  const start = (user: AdminUser, wanted: UserChange) => {
    const target = { name: user.display_name, whose: whose(user), role: user.instance_role };
    const question = changes[wanted].ask?.(target);
    if (question === undefined) change.mutate({ user_id: user.id, change: wanted });
    else setAsking({ kind: "change", user, change: wanted, question });
  };

  // Every refused change, account by account: a second one does not take the first one's away.
  const refused = failures(change.attempts).flatMap(([user_id, error]) => {
    const user = users.data?.find(({ id }) => id === user_id);
    const failure = failureOf(error, changeRefusals);
    return user === undefined || failure === null ? [] : [{ user, failure }];
  });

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
      {refused.map(({ user, failure }) => (
        <FormError key={user.id} className="mb-4">
          The account of {user.display_name} was not changed. {failure.message}
        </FormError>
      ))}
      <ListSection
        query={users}
        what="the accounts"
        caption="Accounts on this server"
        columns={columns}
        rowKey={(user) => user.id}
        actions={(user) => (
          <RowMenu
            subject={user.display_name}
            busy={change.attempts.get(user.id)?.status === "pending"}
          >
            {statuses[user.account.status].canReset && (
              <MenuItem onClick={() => setAsking({ kind: "reset", user })}>
                Make a reset link…
              </MenuItem>
            )}
            {changesFor(user, whose(user)).map((wanted) => (
              <MenuItem
                key={wanted}
                tone={wanted === "disable" ? "danger" : "default"}
                onClick={() => start(user, wanted)}
              >
                {changes[wanted].item}
              </MenuItem>
            ))}
          </RowMenu>
        )}
        empty={{ icon: Users, title: "No accounts yet" }}
      />
      {asking.kind === "change" && (
        <Confirm
          {...asking.question}
          onConfirm={() => change.mutateAsync({ user_id: asking.user.id, change: asking.change })}
          refusals={changeRefusals}
          onClose={close}
        />
      )}
      {asking.kind === "reset" && (
        <Confirm
          {...resetQuestion(asking.user.display_name)}
          onConfirm={() => reset.mutateAsync(asking.user.id)}
          refusals={resetRefusals}
          onClose={close}
        />
      )}
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </SettingsPage>
  );
}

/** Every account on the server, for its admins: disable, enable, admin role, reset link. */
export function UsersPage() {
  return (
    <AdminFrame>
      <AllUsers />
    </AdminFrame>
  );
}
