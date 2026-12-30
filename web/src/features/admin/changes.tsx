import type { AccountRole, AccountStatus, AdminUser, DisabledBy, UserChange } from "@/api/types";
import type { Question } from "@/features/settings";

/** Whether the account is the viewer's own: some changes mean something else then. */
export type Whose = "own" | "other";

/** Whom a change is made to. */
export interface Target {
  name: string;
  whose: Whose;
  role: AccountRole;
  account: AccountStatus;
}

/** What an admin decides against when they enable an account that the provider let go. */
const againstTheProvider =
  " The sign-in provider had let them go. What you say counts more than that: this server does not disable the account again by itself before the provider has let them in once more, at a sign-in or when this server asks about them.";

interface ChangeTexts {
  /** The menu item. It ends in "…", because each of them asks first. */
  item: string;
  /** What the change does and what it does not undo, before it is made. */
  ask: (target: Target) => Question;
}

const giveUp: Question = {
  title: "Give up your server admin role?",
  description:
    "You lose these pages at once, and reset links you made for others stop working. You cannot undo this yourself: another server admin has to make you one again.",
  confirmLabel: "Remove admin role",
  tone: "danger",
};

/** What goes with the role, however somebody came by it. */
const withTheRole =
  "Reset links they made for others stop working. Accounts and admins they made stay. If somebody else used the account, disable it and reset its password instead.";

/** What taking the admin role away means for each way of having it. */
const takeAway: Record<AccountRole, (name: string) => string> = {
  user: (name) => `${name} is not a server admin.`,
  admin: (name) => `${name} can no longer open these pages. ${withTheRole}`,
  admin_by_provider: (name) =>
    `${name} is an admin through a group at the sign-in provider, so this lasts only until they next sign in, or for a few minutes if this server asks the provider again. To end it for good, take them out of that group at the provider. ${withTheRole}`,
};

/** Every change an admin can make to an account. */
export const changes: Record<UserChange, ChangeTexts> = {
  disable: {
    item: "Disable account…",
    ask: ({ name }) => ({
      title: `Disable the account of ${name}?`,
      description: (
        <>
          Signs {name} out everywhere and stops their API tokens. Their workspaces, roles and pages
          stay, and an admin of this server can enable the account again. Nobody else can, nor the
          sign-in provider. The public links that they keep end for good.{" "}
          <strong className="font-semibold text-ink">
            If the account was broken into, also make a reset link before you enable it again.
          </strong>{" "}
          An intruder may have connected a sign-in of their own, and only a password reset removes
          that.
        </>
      ),
      confirmLabel: "Disable account",
      tone: "danger",
    }),
  },
  enable: {
    item: "Enable account…",
    // Disabling ended every session of the account, and enabling brings none of them back.
    ask: ({ name, account }) => ({
      title: `Enable the account of ${name}?`,
      description: `${name} was signed out everywhere when the account was disabled, and has to sign in again. The password they had works again at once, and so do their API tokens and the invites they made. If they should choose a new password first, cancel this and make a reset link: it works while the account is disabled, too.${account.status === "disabled" && account.by === "provider" ? againstTheProvider : ""}`,
      confirmLabel: "Enable account",
      tone: "default",
    }),
  },
  make_admin: {
    item: "Make server admin…",
    ask: ({ name }) => ({
      title: `Make ${name} a server admin?`,
      description:
        "Server admins create workspaces, disable accounts and make reset links for anyone. With a reset link an admin can get into any account, and so into any workspace.",
      confirmLabel: "Make admin",
      tone: "default",
    }),
  },
  remove_admin: {
    item: "Remove server admin…",
    ask: ({ name, whose, role }) =>
      whose === "own"
        ? giveUp
        : {
            title: `Take the server admin role from ${name}?`,
            description: takeAway[role](name),
            confirmLabel: "Remove admin role",
            tone: "danger",
          },
  },
};

/**
 * What each role on the server is shown as, and the changes that lead out of it. Someone who is
 * an admin through the provider can be made one for good, or stop being one until they sign in
 * again.
 */
export const roles: Record<AccountRole, { badge: string | null; changes: readonly UserChange[] }> =
  {
    user: { badge: null, changes: ["make_admin"] },
    admin: { badge: "Admin", changes: ["remove_admin"] },
    admin_by_provider: {
      badge: "Admin through single sign-on",
      changes: ["make_admin", "remove_admin"],
    },
  };

type Status = AccountStatus["status"];

/** Whether an admin can enable or disable an account that is as it is. */
function switches(account: AccountStatus): readonly UserChange[] {
  if (account.status === "enabled") return ["disable"];
  // One that the provider disabled comes back with a sign-in there, unless an admin disables it too.
  return account.by === "provider" ? ["enable", "disable"] : ["enable"];
}

/** What a disabled account is shown as, by who disabled it. */
const disabled: Record<DisabledBy, string> = {
  admin: "Disabled",
  provider: "Disabled by the sign-in provider",
};

export const standing = (account: AccountStatus): string | null =>
  account.status === "disabled" ? disabled[account.by] : null;

/** What the server refuses when it is done to one's own account. */
const notToOneself: readonly UserChange[] = ["disable", "make_admin"];

/** The changes on offer for an account, the most drastic last. */
export function changesFor(user: AdminUser, whose: Whose): readonly UserChange[] {
  const all = [...roles[user.instance_role].changes, ...switches(user.account)];
  return whose === "own" ? all.filter((change) => !notToOneself.includes(change)) : all;
}

/** What a reset link does not do by itself, for an account that can sign in and one that cannot. */
const untilUsed: Record<Status, string> = {
  enabled:
    "The old password works until the link is used. If the account was broken into, disable it first.",
  disabled:
    "The account stays disabled when the link is used. Enable it only afterwards: as soon as it is enabled, the old password works again.",
};

export function resetQuestion(name: string, status: Status): Question {
  return {
    title: `Make a reset link for ${name}?`,
    description: `Whoever opens the link can choose a new password for this account, so give it to ${name} only. It works for 24 hours and replaces an older link. ${untilUsed[status]} Using the link signs ${name} out everywhere, deletes their API tokens, cancels the invites they made that are still open, and disconnects single sign-on.`,
    confirmLabel: "Make reset link",
    tone: "default",
  };
}
