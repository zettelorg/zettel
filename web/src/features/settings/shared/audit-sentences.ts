import type { AuditAction, AuditEntry } from "@/api/types";

/** How a log calls the people its entries cannot name. */
export interface AuditNames {
  /** Whom an entry is about, once their account is deleted: "an account that was deleted". */
  unknownPerson: string;
  /** How to call whoever acted when the entry names nobody, at the start of a sentence. */
  nobody: string;
}

/** An entry with its names filled in. `detail` is a name or a role, as the server wrote it. */
interface Told {
  actor: string;
  subject: string;
  detail: string;
  /** The name of the space an entry is about, or `null` for one the reader cannot open. */
  space: string | null;
}

/** "a member", "an admin". */
function a(word: string): string {
  return `${/^[aeiou]/i.test(word) ? "an" : "a"} ${word}`;
}

/**
 * One sentence for everything that is logged. A new action in the API does not compile until it
 * has its sentence here.
 */
export const sentences = {
  instance_claimed: ({ actor }) => `${actor} set up this server.`,
  workspace_created: ({ actor, detail }) => `${actor} created the workspace ${detail}.`,
  workspace_deleted: ({ actor, detail }) => `${actor} deleted the workspace ${detail}.`,
  user_disabled: ({ actor, subject }) => `${actor} disabled the account of ${subject}.`,
  user_enabled: ({ actor, subject }) => `${actor} enabled the account of ${subject} again.`,
  user_made_admin: ({ actor, subject }) => `${actor} made ${subject} a server admin.`,
  user_admin_removed: ({ actor, subject }) =>
    `${actor} took the server admin role from ${subject}.`,
  reset_link_created: ({ actor, subject }) => `${actor} made a password reset link for ${subject}.`,
  password_reset: ({ subject }) => `${subject} chose a new password with a reset link.`,
  sso_account_created: ({ subject }) =>
    `${subject} got an account by signing in with single sign-on.`,
  sso_connected: ({ subject }) => `${subject} connected their account to single sign-on.`,
  sso_disconnected: ({ subject }) =>
    `The account of ${subject} was disconnected from single sign-on.`,
  sso_admin_granted: ({ subject }) =>
    `${subject} became a server admin through a group at the sign-in provider.`,
  sso_admin_revoked: ({ subject }) =>
    `${subject} stopped being a server admin through the sign-in provider.`,
  workspace_renamed: ({ actor, detail }) => `${actor} renamed the workspace to ${detail}.`,
  member_joined: ({ subject, detail }) => `${subject} joined as ${a(detail)}.`,
  member_joined_by_group: ({ subject, detail }) =>
    `${subject} joined as ${a(detail)} through a group at the sign-in provider.`,
  member_role_changed: ({ actor, subject, detail }) =>
    `${actor} changed the role of ${subject} from ${detail.replace(" → ", " to ")}.`,
  member_removed: ({ actor, subject }) => `${actor} removed ${subject} from the workspace.`,
  member_left: ({ subject }) => `${subject} left the workspace.`,
  owner_recovered: ({ actor, subject }) =>
    `${actor} made ${subject} an owner, because no owner could sign in.`,
  group_created: ({ actor, detail }) => `${actor} created the group ${detail}.`,
  group_renamed: ({ actor, detail }) => `${actor} renamed a group to ${detail}.`,
  group_deleted: ({ actor, detail }) => `${actor} deleted the group ${detail}.`,
  group_member_added: ({ actor, subject, detail }) =>
    `${actor} added ${subject} to the group ${detail}.`,
  group_member_removed: ({ actor, subject, detail }) =>
    `${actor} removed ${subject} from the group ${detail}.`,
  invite_created: ({ actor, detail }) => `${actor} made an invite for ${a(detail)}.`,
  invite_link_renewed: ({ actor }) => `${actor} made a new link for an invite.`,
  invite_revoked: ({ actor }) => `${actor} revoked an invite.`,
  token_created: ({ actor, detail }) => `${actor} made an API token with the scope ${detail}.`,
  token_revoked: ({ actor }) => `${actor} revoked an API token.`,
  space_created: ({ actor, space }) => `${actor} created ${theSpace(space)}.`,
  space_deleted: ({ actor, space }) => `${actor} deleted ${theSpace(space)}.`,
  space_access_changed: ({ actor }) => `${actor} changed who can open a space.`,
  access_taken_over: ({ actor, detail }) =>
    `${actor} took over pages that nobody could manage any more. Reason given: ${detail}`,
} satisfies Record<AuditAction, (told: Told) => string>;

/** A space by its name. The server leaves the name out of an entry about one the reader cannot open. */
function theSpace(name: string | null): string {
  return name === null ? "a space you cannot open" : `the space ${name}`;
}

/**
 * What happened, in one sentence. The entry brings the name of whom it is about as they are
 * called now, also when they have left since.
 */
export function sentence(entry: AuditEntry, names: AuditNames): string {
  const text = sentences[entry.action]({
    actor: entry.actor?.display_name ?? names.nobody,
    subject: entry.subject_name ?? names.unknownPerson,
    detail: entry.detail ?? "(no name)",
    space: entry.detail,
  });
  // Some sentences start with whom they are about, who may be "someone who has left".
  return text.charAt(0).toUpperCase() + text.slice(1);
}
