import type { AccountStatus, AdminUser, InstanceRole, UserChange } from "@/api/types";
import type { Question } from "@/features/settings";

/** Whether the account is the viewer's own: some changes mean something else then. */
export type Whose = "own" | "other";

interface ChangeTexts {
  /** The menu item. One that asks first ends in "…". */
  item: string;
  /** `null` for a change that loses nothing, which is made at once. */
  ask: ((name: string, whose: Whose) => Question) | null;
}

/** Every change an admin can make to an account. */
export const changes: Record<UserChange, ChangeTexts> = {
  disable: {
    item: "Disable account…",
    ask: (name) => ({
      title: `Disable the account of ${name}?`,
      description: `${name} is signed out everywhere at once and cannot sign in. Their workspaces, roles and pages stay as they are, and invite links they made are refused meanwhile. You can enable the account again.`,
      confirmLabel: "Disable account",
      tone: "danger",
    }),
  },
  enable: { item: "Enable account", ask: null },
  make_admin: {
    item: "Make server admin…",
    ask: (name) => ({
      title: `Make ${name} a server admin?`,
      description:
        "Server admins create workspaces, disable accounts and make reset links for anyone. With a reset link an admin can get into any account, and so into any workspace.",
      confirmLabel: "Make admin",
      tone: "default",
    }),
  },
  remove_admin: {
    item: "Remove server admin…",
    ask: (name, whose) =>
      whose === "own"
        ? {
            title: "Give up your server admin role?",
            description:
              "You lose these pages at once. You cannot undo this yourself: another server admin has to make you one again.",
            confirmLabel: "Remove admin role",
            tone: "danger",
          }
        : {
            title: `Take the server admin role from ${name}?`,
            description: `${name} can no longer open these pages. Their workspaces and their roles in them stay as they are.`,
            confirmLabel: "Remove admin role",
            tone: "danger",
          },
  },
};

/** What each role on the server is shown as, and the change that leads out of it. */
export const roles: Record<InstanceRole, { badge: string | null; change: UserChange }> = {
  user: { badge: null, change: "make_admin" },
  admin: { badge: "Admin", change: "remove_admin" },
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

/** The changes on offer for an account, the most drastic last. Nobody disables their own. */
export function changesFor(user: AdminUser, whose: Whose): readonly UserChange[] {
  const role = roles[user.instance_role].change;
  const status = statuses[user.account.status].change;
  return whose === "own" && status === "disable" ? [role] : [role, status];
}

export function resetQuestion(name: string): Question {
  return {
    title: `Make a reset link for ${name}?`,
    description: `Whoever opens the link can choose a new password for this account, so give it to ${name} only. It works for 24 hours and replaces an older link. Using it signs ${name} out everywhere and deletes their API tokens.`,
    confirmLabel: "Make reset link",
    tone: "default",
  };
}
