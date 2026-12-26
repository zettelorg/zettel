import type { AccountRole, AccountStatus, AdminUser, UserChange } from "@/api/types";
import type { Question } from "@/features/settings";

/** Whether the account is the viewer's own: some changes mean something else then. */
export type Whose = "own" | "other";

/** Whom a change is made to. */
export interface Target {
  name: string;
  whose: Whose;
  role: AccountRole;
}

interface ChangeTexts {
  /** The menu item. One that asks first ends in "…". */
  item: string;
  /** `null` for a change that loses nothing, which is made at once. */
  ask: ((target: Target) => Question) | null;
}

const giveUp: Question = {
  title: "Give up your server admin role?",
  description:
    "You lose these pages at once. You cannot undo this yourself: another server admin has to make you one again.",
  confirmLabel: "Remove admin role",
  tone: "danger",
};

/** What taking the admin role away means for each way of having it. */
const takeAway: Record<AccountRole, (name: string) => string> = {
  user: (name) => `${name} is not a server admin.`,
  admin: (name) =>
    `${name} can no longer open these pages. Their workspaces and their roles in them stay as they are.`,
  admin_by_provider: (name) =>
    `${name} is an admin through a group at the sign-in provider, so this lasts only until they next sign in. To end it for good, take them out of that group at the provider.`,
};

/** Every change an admin can make to an account. */
export const changes: Record<UserChange, ChangeTexts> = {
  disable: {
    item: "Disable account…",
    ask: ({ name }) => ({
      title: `Disable the account of ${name}?`,
      description: `${name} is signed out everywhere at once and cannot sign in. Their workspaces, roles and pages stay as they are, and invite links they made are refused meanwhile. You can enable the account again.`,
      confirmLabel: "Disable account",
      tone: "danger",
    }),
  },
  enable: { item: "Enable account", ask: null },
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

interface StatusTexts {
  badge: string | null;
  change: UserChange;
  /** Whether a reset link could be used: the server refuses one for a disabled account. */
  canReset: boolean;
}

export const statuses: Record<AccountStatus["status"], StatusTexts> = {
  enabled: { badge: null, change: "disable", canReset: true },
  disabled: { badge: "Disabled", change: "enable", canReset: false },
};

/** What the server refuses when it is done to one's own account. */
const notToOneself: readonly UserChange[] = ["disable", "make_admin"];

/** The changes on offer for an account, the most drastic last. */
export function changesFor(user: AdminUser, whose: Whose): readonly UserChange[] {
  const all = [...roles[user.instance_role].changes, statuses[user.account.status].change];
  return whose === "own" ? all.filter((change) => !notToOneself.includes(change)) : all;
}

export function resetQuestion(name: string): Question {
  return {
    title: `Make a reset link for ${name}?`,
    description: `Whoever opens the link can choose a new password for this account, so give it to ${name} only. It works for 24 hours and replaces an older link. Using it signs ${name} out everywhere, deletes their API tokens, cancels the invites they made that are still open, and disconnects single sign-on.`,
    confirmLabel: "Make reset link",
    tone: "default",
  };
}
