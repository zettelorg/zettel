import { describe, expect, it } from "vitest";

import type { AuditAction, AuditEntry } from "@/api/types";
import { testId } from "@/test/ids";

import { anEntry } from "../test-data";
import { sentence, sentences, through, type AuditNames } from "./audit-sentences";

const cy = testId("UserId", 3);

const names: AuditNames = {
  unknownPerson: "an account that was deleted",
  nobody: "A deleted account",
};

function told(action: AuditAction, changes: Partial<AuditEntry> = {}): string {
  return sentence(anEntry(1, { action, subject: cy, subject_name: "Cy", ...changes }), names);
}

describe("what the audit log says", () => {
  it.each<[AuditAction, string | null, string]>([
    ["instance_claimed", null, "Ana set up this server."],
    ["workspace_created", "Family", "Ana created the workspace Family."],
    [
      "workspace_deleted",
      "Family (120 pages, 1 member)",
      "Ana deleted the workspace Family (120 pages, 1 member).",
    ],
    ["user_disabled", null, "Ana disabled the account of Cy."],
    ["user_enabled", null, "Ana enabled the account of Cy again."],
    ["user_made_admin", null, "Ana made Cy a server admin."],
    ["user_deleted", null, "Ana deleted the account of somebody."],
    ["user_admin_removed", null, "Ana took the server admin role from Cy."],
    ["reset_link_created", null, "Ana made a password reset link for Cy."],
    ["password_reset", null, "Cy chose a new password with a reset link."],
    ["sso_account_created", null, "Cy got an account through the sign-in provider."],
    ["sso_connected", null, "Cy connected their account to single sign-on."],
    ["sso_disconnected", null, "The account of Cy was disconnected from single sign-on."],
    [
      "sso_account_given_up",
      null,
      "Ana connected their own account to single sign-on. The account of Cy, which the provider's list had made for them and nobody had used, was disabled.",
    ],
    [
      "sso_admin_granted",
      null,
      "Cy became a server admin through a group at the sign-in provider.",
    ],
    ["sso_admin_revoked", null, "Cy stopped being a server admin through the sign-in provider."],
    [
      "sso_account_disabled",
      null,
      "The account of Cy was disabled, because the sign-in provider let them go.",
    ],
    [
      "sso_account_enabled",
      null,
      "The account of Cy was enabled again, because the sign-in provider lets them in again.",
    ],
    [
      "sso_rule_added",
      "family=home:member:follow",
      "Ana set the rule family=home:member:follow for groups of the sign-in provider.",
    ],
    [
      "sso_rule_changed",
      "family=home:guest",
      "Ana changed a rule for groups of the sign-in provider. It is family=home:guest now.",
    ],
    [
      "sso_rule_removed",
      "family=home:guest",
      "Ana removed the rule family=home:guest for groups of the sign-in provider.",
    ],
    [
      "sso_rule_applied",
      "joined home as member, by the rule staff (all)=home:member",
      "Cy joined home as member, by the rule staff (all)=home:member.",
    ],
    [
      "scim_secret_made",
      null,
      "Ana made a secret with which the sign-in provider can send its people and groups.",
    ],
    [
      "scim_turned_off",
      null,
      "Ana ended that the sign-in provider can send its people and groups.",
    ],
    [
      "scim_held_decided",
      "applied 5 people",
      "Ana decided about people from whom the provider’s list would take something: applied 5 people.",
    ],
    [
      "ai_connection_added",
      "Claude (https://api.example.org)",
      "Ana connected a provider of language models: Claude (https://api.example.org).",
    ],
    [
      "ai_connection_changed",
      "Claude (https://api.example.org)",
      "Ana changed a connection to a provider of language models: Claude (https://api.example.org).",
    ],
    ["ai_connection_key_changed", "Claude", "Ana changed the key of the connection Claude."],
    ["ai_connection_deleted", "Claude", "Ana deleted the connection Claude."],
    [
      "meaning_model_chosen",
      "bge-m3 (http://ollama:11434)",
      "Ana chose bge-m3 (http://ollama:11434) for search by meaning: the text of pages goes there.",
    ],
    [
      "meaning_model_built_in",
      null,
      "Ana chose the model of this server for search by meaning: nothing leaves it.",
    ],
    [
      "assistant_switched_on",
      "large (https://api.example.org)",
      "Ana switched the assistant on. It uses large (https://api.example.org).",
    ],
    ["assistant_switched_off", null, "Ana switched the assistant off."],
    [
      "assistant_taken_away",
      "large (https://api.example.org)",
      "A server admin took away what the assistant used: large (https://api.example.org). It is off until an admin of this workspace chooses again.",
    ],
    [
      "assistant_moved",
      "large (http://192.168.1.20:11434)",
      "A server admin gave the assistant's connection another address. It uses large (http://192.168.1.20:11434) now, and everybody is asked again before their text goes there.",
    ],
    ["space_opened_to_assistant", null, "Ana opened a space to the assistant."],
    ["space_closed_to_assistant", null, "Ana closed a space to the assistant."],
    ["workspace_renamed", "The Smiths", "Ana renamed the workspace to The Smiths."],
    ["member_joined", "member", "Cy joined as a member."],
    ["member_joined", "admin", "Cy joined as an admin."],
    [
      "member_joined_by_group",
      "member",
      "Cy joined as a member through a group at the sign-in provider.",
    ],
    [
      "member_joined_by_group",
      "guest (staff (all)=home:guest)",
      "Cy joined as a guest through a group at the sign-in provider, by the rule staff (all)=home:guest.",
    ],
    [
      "member_role_changed_by_group",
      "admin → member (family=home:member:follow)",
      "The role of Cy changed from admin to member with their groups at the sign-in provider, by the rule family=home:member:follow.",
    ],
    [
      "member_removed_by_group",
      "family=home:member:follow",
      "Cy was removed from the workspace, because the sign-in provider no longer lists them in the group of the rule family=home:member:follow.",
    ],
    ["member_role_changed", "member → admin", "Ana changed the role of Cy from member to admin."],
    ["member_removed", null, "Ana removed Cy from the workspace."],
    [
      "member_given_up",
      null,
      "The account of Cy is no longer a member: nobody had ever used it, and its person has connected another one.",
    ],
    [
      "member_deleted",
      null,
      "An account was deleted, and left the workspace. Its private pages are in the trash, and are gone for good 30 days later.",
    ],
    ["member_left", null, "Cy left the workspace."],
    ["owner_recovered", null, "Ana made Cy an owner, because no owner could sign in."],
    ["group_created", "Design", "Ana created the group Design."],
    ["group_renamed", "Studio", "Ana renamed a group to Studio."],
    ["group_deleted", "Design", "Ana deleted the group Design."],
    ["group_member_added", "Design", "Ana added Cy to the group Design."],
    ["group_member_removed", "Design", "Ana removed Cy from the group Design."],
    [
      "group_member_added_by_group",
      "parents=home:Parents",
      "Cy is in a group here because of a group at the sign-in provider, by the rule parents=home:Parents.",
    ],
    [
      "group_member_removed_by_group",
      "parents=home:Parents",
      "Cy is no longer in a group here, because the sign-in provider no longer lists them in the group of the rule parents=home:Parents.",
    ],
    [
      "member_disconnected",
      "family=home:member:follow",
      "Cy disconnected their account from the sign-in provider, and left the workspace with it. The rule family=home:member:follow had let them in.",
    ],
    [
      "group_member_disconnected",
      "parents=home:Parents",
      "Cy disconnected their account from the sign-in provider, and left a group here with it. The rule parents=home:Parents had put them in.",
    ],
    ["invite_created", "guest", "Ana made an invite for a guest."],
    ["invite_link_renewed", null, "Ana made a new link for an invite."],
    ["invite_revoked", null, "Ana revoked an invite."],
    ["token_created", "read", "Ana made an API token with the scope read."],
    ["token_revoked", null, "Ana revoked an API token."],
    ["space_created", "Engineering", "Ana created the space Engineering."],
    ["space_renamed", "Labs", "Ana renamed a space to Labs."],
    ["space_deleted", "Engineering", "Ana deleted the space Engineering."],
    ["space_access_changed", null, "Ana changed who can open a space."],
    [
      "private_space_returned",
      null,
      "Ana gave Cy their private space back. Nobody else can open it any more.",
    ],
    ["tag_deleted", "Recipes", "Ana deleted the tag Recipes."],
    ["property_deleted", "Status", "Ana deleted the property Status."],
    ["option_deleted", "Status: Doing", "Ana deleted an option of a property, Status: Doing."],
    ["page_invite_created", null, "Ana invited a guest to a page."],
    ["page_invite_link_renewed", null, "Ana made a new link for an invite to a page."],
    ["page_invite_revoked", null, "Ana revoked an invite to a page."],
    [
      "access_taken_over",
      "The owner left",
      "Ana took over pages that nobody could manage any more. Reason given: The owner left",
    ],
  ])("%s with %j: %s", (action, detail, text) => {
    expect(told(action, { detail })).toBe(text);
  });

  it("has a case above for every action there is", () => {
    // The compiler keeps `sentences` complete. This number keeps the table above complete: with
    // a new action, add its case there and count again.
    expect(Object.keys(sentences)).toHaveLength(85);
  });

  it.each<[AuditAction, string | null, string | null, string]>([
    [
      "public_link_created",
      "page",
      "Soup",
      "Ana made a public link: anybody who has it can read the page Soup.",
    ],
    [
      "public_link_created",
      "page",
      null,
      "Ana made a public link: anybody who has it can read a page you cannot open.",
    ],
    ["page_version_restored", null, "Soup", "Ana put an older version of the page Soup back."],
    ["public_link_changed", "page", "Soup", "Ana changed a public link of the page Soup."],
    [
      "public_link_taken",
      "0198c5a0-0000-7000-8000-000000000004 Ben Okri",
      "Soup",
      "Ana keeps a public link of the page Soup now, which Ben Okri kept before.",
    ],
    ["public_link_renewed", null, "", "Ana gave a public link of a page a new address."],
    [
      "public_link_address_shown",
      null,
      "Soup",
      "Ana had the address of a public link of the page Soup shown again.",
    ],
    ["public_link_ended", "withdrawn", "Soup", "Ana ended a public link of the page Soup."],
    [
      "public_link_ended",
      "expired",
      "Soup",
      "A public link of the page Soup ended: its end date came.",
    ],
    ["public_links_turned_on", null, "Work", "Ana turned public links on."],
    [
      "public_links_turned_off",
      null,
      "Work",
      "Ana turned public links off, which ended all there were.",
    ],
    [
      "comment_removed",
      null,
      "Soup",
      "Ana deleted a comment that somebody else wrote on the page Soup.",
    ],
    [
      "comment_removed",
      null,
      null,
      "Ana deleted a comment that somebody else wrote on a page you cannot open.",
    ],
    ["thread_removed", null, "Soup", "Ana deleted a thread of comments on the page Soup."],
  ])("%s with %j about %j: %s", (action, detail, subject_name, text) => {
    const subject = subject_name === null ? null : testId("PageId", 1);
    expect(told(action, { detail, subject, subject_name })).toBe(text);
  });

  it.each<[AuditAction, string]>([
    ["space_created", "Ana created a space you cannot open."],
    ["space_renamed", "Ana renamed a space you cannot open."],
    ["space_deleted", "Ana deleted a space you cannot open."],
    ["space_access_changed", "Ana changed who can open a space you cannot open."],
    ["space_opened_to_assistant", "Ana opened a space you cannot open to the assistant."],
    ["space_closed_to_assistant", "Ana closed a space you cannot open to the assistant."],
  ])("does not name a space that is hidden from the reader: %s", (action, text) => {
    expect(told(action, { subject: null, subject_name: null, detail: null })).toBe(text);
  });

  it("names someone who has left since by the name the entry brings", () => {
    // Nobody in any list has this id any more. The server sends what they are called.
    const left = { subject: testId("UserId", 99), subject_name: "Dee" };
    expect(told("member_removed", left)).toBe("Ana removed Dee from the workspace.");
  });

  it("says so when the account an entry is about was deleted", () => {
    expect(told("member_removed", { subject_name: null })).toBe(
      "Ana removed an account that was deleted from the workspace.",
    );
  });

  it("tells an account that somebody deleted themselves from one that an admin did", () => {
    const actor = { user_id: cy, display_name: "Deleted person" };
    expect(told("user_deleted", { actor })).toBe("Somebody deleted their own account.");
  });

  it("starts with a capital, whoever it starts with", () => {
    expect(told("member_left", { subject_name: null })).toBe(
      "An account that was deleted left the workspace.",
    );
  });

  it("names nobody in particular when the entry has no actor", () => {
    expect(told("invite_revoked", { actor: null })).toBe("A deleted account revoked an invite.");
  });

  it("stays a sentence when a detail is missing", () => {
    expect(told("group_created", { detail: null })).toBe("Ana created the group (no name).");
  });
});

describe("through what something was done", () => {
  it("is not said of a person in a browser", () => {
    expect(through({ kind: "session" })).toBeNull();
  });

  it("names the API token, which is called after its program, and how it came", () => {
    expect(through({ kind: "mcp", token: "Claude Code on the laptop" })).toBe(
      "Through the API token “Claude Code on the laptop”, as an AI client.",
    );
    expect(through({ kind: "rest", token: "Backup script" })).toBe(
      "Through the API token “Backup script”, over the API or the command line.",
    );
  });
});
