import type { AuditAction, AuditEntry, AuditVia, TokenVia } from "@/api/types";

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
  /** The space an entry is about, as it was called then. */
  space: string;
  /** The page an entry is about, as it is called now. */
  page: string;
  /** Whether somebody did it to their own account. */
  isOwn: boolean;
  /** Whether the reader may not know which space or database it was: the server then sends neither id nor name. */
  isHidden: boolean;
}

const hiddenSpace = "a space you cannot open";
const hiddenDatabase = "a database you cannot open";

/** Why a public link ended, by the word that the server gives. */
const linkEnds: Record<string, string> = {
  expired: "its end date came",
  page_trashed: "the page went to the trash",
  keeper_lost_access: "whoever kept it lost full access to the page",
  keeper_disabled: "the account of whoever kept it was disabled",
  turned_off: "public links were turned off",
};

function linkEnded({ actor, page, detail }: Told): string {
  const why = linkEnds[detail];
  return why === undefined
    ? `${actor} ended a public link of ${page}.`
    : `A public link of ${page} ended: ${why}.`;
}

function pageOf({ subject, subject_name }: AuditEntry): string {
  if (subject === null) return "a page you cannot open";
  return subject_name === null || subject_name === "" ? "a page" : `the page ${subject_name}`;
}

/** "a member", "an admin". */
function a(word: string): string {
  return `${/^[aeiou]/i.test(word) ? "an" : "a"} ${word}`;
}

/**
 * What a rule for groups of the sign-in provider did, and the rule as it is written in the settings:
 * "member (family=home:member)". Older entries say only what.
 */
function byRule(detail: string): { what: string; by: string } {
  const start = detail.indexOf(" (");
  if (start < 0) return { what: detail, by: "" };
  return { what: detail.slice(0, start), by: `, by the rule ${detail.slice(start + 2, -1)}` };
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
  // Who it was is not known any more, here or anywhere.
  user_deleted: ({ actor, isOwn }) =>
    isOwn ? "Somebody deleted their own account." : `${actor} deleted the account of somebody.`,
  user_made_admin: ({ actor, subject }) => `${actor} made ${subject} a server admin.`,
  user_admin_removed: ({ actor, subject }) =>
    `${actor} took the server admin role from ${subject}.`,
  reset_link_created: ({ actor, subject }) => `${actor} made a password reset link for ${subject}.`,
  password_reset: ({ subject }) => `${subject} chose a new password with a reset link.`,
  sso_account_created: ({ subject }) => `${subject} got an account through the sign-in provider.`,
  sso_connected: ({ subject }) => `${subject} connected their account to single sign-on.`,
  sso_disconnected: ({ subject }) =>
    `The account of ${subject} was disconnected from single sign-on.`,
  sso_account_given_up: ({ actor, subject }) =>
    `${actor} connected their own account to single sign-on. The account of ${subject}, which the provider's list had made for them and nobody had used, was disabled.`,
  sso_admin_granted: ({ subject }) =>
    `${subject} became a server admin through a group at the sign-in provider.`,
  sso_admin_revoked: ({ subject }) =>
    `${subject} stopped being a server admin through the sign-in provider.`,
  sso_account_disabled: ({ subject }) =>
    `The account of ${subject} was disabled, because the sign-in provider let them go.`,
  sso_account_enabled: ({ subject }) =>
    `The account of ${subject} was enabled again, because the sign-in provider lets them in again.`,
  sso_rule_added: ({ actor, detail }) =>
    `${actor} set the rule ${detail} for groups of the sign-in provider.`,
  sso_rule_changed: ({ actor, detail }) =>
    `${actor} changed a rule for groups of the sign-in provider. It is ${detail} now.`,
  sso_rule_removed: ({ actor, detail }) =>
    `${actor} removed the rule ${detail} for groups of the sign-in provider.`,
  sso_rule_applied: ({ subject, detail }) => `${subject} ${detail}.`,
  scim_secret_made: ({ actor }) =>
    `${actor} made a secret with which the sign-in provider can send its people and groups.`,
  scim_turned_off: ({ actor }) =>
    `${actor} ended that the sign-in provider can send its people and groups.`,
  scim_held_decided: ({ actor, detail }) =>
    `${actor} decided about people from whom the provider’s list would take something: ${detail}.`,
  ai_connection_added: ({ actor, detail }) =>
    `${actor} connected a provider of language models: ${detail}.`,
  ai_connection_changed: ({ actor, detail }) =>
    `${actor} changed a connection to a provider of language models: ${detail}.`,
  ai_connection_key_changed: ({ actor, detail }) =>
    `${actor} changed the key of the connection ${detail}.`,
  ai_connection_deleted: ({ actor, detail }) => `${actor} deleted the connection ${detail}.`,
  meaning_model_chosen: ({ actor, detail }) =>
    `${actor} chose ${detail} for search by meaning: the text of pages goes there.`,
  meaning_model_built_in: ({ actor }) =>
    `${actor} chose the model of this server for search by meaning: nothing leaves it.`,
  assistant_switched_on: ({ actor, detail }) =>
    `${actor} switched the assistant on. It uses ${detail}.`,
  assistant_switched_off: ({ actor }) => `${actor} switched the assistant off.`,
  assistant_taken_away: ({ detail }) =>
    `A server admin took away what the assistant used: ${detail}. It is off until an admin of this workspace chooses again.`,
  assistant_moved: ({ detail }) =>
    `A server admin gave the assistant's connection another address. It uses ${detail} now, and everybody is asked again before their text goes there.`,
  space_opened_to_assistant: ({ actor, isHidden }) =>
    `${actor} opened ${isHidden ? hiddenSpace : "a space"} to the assistant.`,
  space_closed_to_assistant: ({ actor, isHidden }) =>
    `${actor} closed ${isHidden ? hiddenSpace : "a space"} to the assistant.`,
  workspace_renamed: ({ actor, detail }) => `${actor} renamed the workspace to ${detail}.`,
  member_joined: ({ subject, detail }) => `${subject} joined as ${a(detail)}.`,
  member_joined_by_group: ({ subject, detail }) => {
    const { what, by } = byRule(detail);
    return `${subject} joined as ${a(what)} through a group at the sign-in provider${by}.`;
  },
  member_role_changed: ({ actor, subject, detail }) =>
    `${actor} changed the role of ${subject} from ${detail.replace(" → ", " to ")}.`,
  member_role_changed_by_group: ({ subject, detail }) => {
    const { what, by } = byRule(detail);
    return `The role of ${subject} changed from ${what.replace(" → ", " to ")} with their groups at the sign-in provider${by}.`;
  },
  member_removed: ({ actor, subject }) => `${actor} removed ${subject} from the workspace.`,
  member_removed_by_group: ({ subject, detail }) =>
    `${subject} was removed from the workspace, because the sign-in provider no longer lists them in the group of the rule ${detail}.`,
  member_disconnected: ({ subject, detail }) =>
    `${subject} disconnected their account from the sign-in provider, and left the workspace with it. The rule ${detail} had let them in.`,
  member_given_up: ({ subject }) =>
    `The account of ${subject} is no longer a member: nobody had ever used it, and its person has connected another one.`,
  member_deleted: () =>
    "An account was deleted, and left the workspace. Its private pages are in the trash, and are gone for good 30 days later.",
  member_left: ({ subject }) => `${subject} left the workspace.`,
  owner_recovered: ({ actor, subject }) =>
    `${actor} made ${subject} an owner, because no owner could sign in.`,
  group_created: ({ actor, detail }) => `${actor} created the group ${detail}.`,
  group_renamed: ({ actor, detail }) => `${actor} renamed a group to ${detail}.`,
  group_deleted: ({ actor, detail }) => `${actor} deleted the group ${detail}.`,
  group_member_added: ({ actor, subject, detail }) =>
    `${actor} added ${subject} to the group ${detail}.`,
  group_member_added_by_group: ({ subject, detail }) =>
    `${subject} is in a group here because of a group at the sign-in provider, by the rule ${detail}.`,
  group_member_removed: ({ actor, subject, detail }) =>
    `${actor} removed ${subject} from the group ${detail}.`,
  group_member_removed_by_group: ({ subject, detail }) =>
    `${subject} is no longer in a group here, because the sign-in provider no longer lists them in the group of the rule ${detail}.`,
  group_member_disconnected: ({ subject, detail }) =>
    `${subject} disconnected their account from the sign-in provider, and left a group here with it. The rule ${detail} had put them in.`,
  invite_created: ({ actor, detail }) => `${actor} made an invite for ${a(detail)}.`,
  invite_link_renewed: ({ actor }) => `${actor} made a new link for an invite.`,
  invite_revoked: ({ actor }) => `${actor} revoked an invite.`,
  page_invite_created: ({ actor }) => `${actor} invited a guest to a page.`,
  page_invite_link_renewed: ({ actor }) => `${actor} made a new link for an invite to a page.`,
  page_invite_revoked: ({ actor }) => `${actor} revoked an invite to a page.`,
  token_created: ({ actor, detail }) => `${actor} made an API token with the scope ${detail}.`,
  token_revoked: ({ actor }) => `${actor} revoked an API token.`,
  space_created: ({ actor, space }) => `${actor} created ${space}.`,
  space_renamed: ({ actor, detail, isHidden }) =>
    isHidden ? `${actor} renamed ${hiddenSpace}.` : `${actor} renamed a space to ${detail}.`,
  space_deleted: ({ actor, space }) => `${actor} deleted ${space}.`,
  space_access_changed: ({ actor, isHidden }) =>
    `${actor} changed who can open ${isHidden ? hiddenSpace : "a space"}.`,
  private_space_returned: ({ actor, subject }) =>
    `${actor} gave ${subject} their private space back. Nobody else can open it any more.`,
  tag_deleted: ({ actor, detail }) => `${actor} deleted the tag ${detail}.`,
  property_deleted: ({ actor, detail, isHidden }) =>
    `${actor} deleted ${isHidden ? `a property of ${hiddenDatabase}` : `the property ${detail}`}.`,
  // The detail names the property and then the option: "Status: Doing".
  option_deleted: ({ actor, detail, isHidden }) =>
    `${actor} deleted ${isHidden ? `an option of a property of ${hiddenDatabase}` : `an option of a property, ${detail}`}.`,
  page_version_restored: ({ actor, page }) => `${actor} put an older version of ${page} back.`,
  access_taken_over: ({ actor, detail }) =>
    `${actor} took over pages that nobody could manage any more. Reason given: ${detail}`,
  public_link_created: ({ actor, page }) =>
    `${actor} made a public link: anybody who has it can read ${page}.`,
  public_link_changed: ({ actor, page }) => `${actor} changed a public link of ${page}.`,
  // The id of the link, and the name of whoever kept it.
  public_link_taken: ({ actor, page, detail }) =>
    `${actor} keeps a public link of ${page} now, which ${detail.slice(detail.indexOf(" ") + 1)} kept before.`,
  public_link_renewed: ({ actor, page }) => `${actor} gave a public link of ${page} a new address.`,
  public_link_address_shown: ({ actor, page }) =>
    `${actor} had the address of a public link of ${page} shown again.`,
  public_link_ended: linkEnded,
  public_links_turned_on: ({ actor }) => `${actor} turned public links on.`,
  public_links_turned_off: ({ actor }) =>
    `${actor} turned public links off, which ended all there were.`,
  comment_removed: ({ actor, page }) =>
    `${actor} deleted a comment that somebody else wrote on ${page}.`,
  thread_removed: ({ actor, page }) => `${actor} deleted a thread of comments on ${page}.`,
} satisfies Record<AuditAction, (told: Told) => string>;

/**
 * What happened, in one sentence. The entry brings the name of whom it is about as they are
 * called now, also when they have left since.
 */
export function sentence(entry: AuditEntry, names: AuditNames): string {
  const isHidden = entry.subject === null;
  const text = sentences[entry.action]({
    isHidden,
    isOwn: entry.actor !== null && String(entry.actor.user_id) === entry.subject,
    space: isHidden ? hiddenSpace : `the space ${entry.detail ?? "(no name)"}`,
    page: pageOf(entry),
    actor: entry.actor?.display_name ?? names.nobody,
    subject: entry.subject_name ?? names.unknownPerson,
    detail: entry.detail ?? "(no name)",
  });
  // Some sentences start with whom they are about, who may be "someone who has left".
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/**
 * How a program reached the server, as it reads after the name of its token. An AI client asks
 * the person before a change; a script or the command line asks nobody.
 */
export const viaWords: Record<TokenVia, string> = {
  mcp: "as an AI client",
  rest: "over the API or the command line",
};

/**
 * Through what somebody did it, when that was a program with one of their API tokens: the token
 * is named after the program. `null` for a person in a browser.
 */
export function through(via: AuditVia): string | null {
  switch (via.kind) {
    case "session":
      return null;
    case "rest":
    case "mcp":
      return `Through the API token “${via.token}”, ${viaWords[via.kind]}.`;
  }
}
