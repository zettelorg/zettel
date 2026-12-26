import type { AuditAction, AuditEntry } from "@/api/types";

/** What a log knows about the people in its entries. */
export interface AuditNames {
  /** The name behind an id in an entry, when the screen has it. */
  nameOf: (id: string) => string | null;
  /** How to call a person whose id it cannot name: "someone who is no longer a member". */
  unknownPerson: string;
  /** How to call whoever acted when the entry names nobody, at the start of a sentence. */
  nobody: string;
}

/** An entry with its names filled in. `detail` is a name or a role, as the server wrote it. */
interface Told {
  actor: string;
  subject: string;
  detail: string;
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
  workspace_renamed: ({ actor, detail }) => `${actor} renamed the workspace to ${detail}.`,
  member_joined: ({ subject, detail }) => `${subject} joined as ${a(detail)}.`,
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
  space_created: ({ actor, detail }) => `${actor} created the space ${detail}.`,
  space_deleted: ({ actor, detail }) => `${actor} deleted the space ${detail}.`,
  space_access_changed: ({ actor }) => `${actor} changed who can open a space.`,
  access_taken_over: ({ actor, detail }) =>
    `${actor} took over pages that nobody could manage any more. Reason given: ${detail}`,
} satisfies Record<AuditAction, (told: Told) => string>;

/** What happened, in one sentence. Ids become names where `names` has them. */
export function sentence(entry: AuditEntry, names: AuditNames): string {
  const known = entry.subject === null ? null : names.nameOf(entry.subject);
  const text = sentences[entry.action]({
    actor: entry.actor?.display_name ?? names.nobody,
    subject: known ?? names.unknownPerson,
    detail: entry.detail ?? "(no name)",
  });
  // Some sentences start with whom they are about, who may be "someone who has left".
  return text.charAt(0).toUpperCase() + text.slice(1);
}
