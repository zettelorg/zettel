import { describe, expect, it } from "vitest";

import type { AuditAction, AuditEntry } from "@/api/types";
import { testId } from "@/test/ids";

import { anEntry } from "../test-data";
import { sentence, sentences, type AuditNames } from "./audit-sentences";

const cy = testId("UserId", 3);

const names: AuditNames = {
  nameOf: (id) => (id === cy ? "Cy" : null),
  unknownPerson: "someone who has left",
  nobody: "A deleted account",
};

function told(action: AuditAction, changes: Partial<AuditEntry> = {}): string {
  return sentence(anEntry(1, { action, subject: cy, ...changes }), names);
}

describe("what the audit log says", () => {
  it.each<[AuditAction, string | null, string]>([
    ["instance_claimed", null, "Ana set up this server."],
    ["workspace_created", "Family", "Ana created the workspace Family."],
    ["workspace_deleted", "Family", "Ana deleted the workspace Family."],
    ["user_disabled", null, "Ana disabled the account of Cy."],
    ["user_enabled", null, "Ana enabled the account of Cy again."],
    ["user_made_admin", null, "Ana made Cy a server admin."],
    ["user_admin_removed", null, "Ana took the server admin role from Cy."],
    ["reset_link_created", null, "Ana made a password reset link for Cy."],
    ["password_reset", null, "Cy chose a new password with a reset link."],
    ["workspace_renamed", "The Smiths", "Ana renamed the workspace to The Smiths."],
    ["member_joined", "member", "Cy joined as a member."],
    ["member_joined", "admin", "Cy joined as an admin."],
    ["member_role_changed", "member → admin", "Ana changed the role of Cy from member to admin."],
    ["member_removed", null, "Ana removed Cy from the workspace."],
    ["member_left", null, "Cy left the workspace."],
    ["owner_recovered", null, "Ana made Cy an owner, because no owner could sign in."],
    ["group_created", "Design", "Ana created the group Design."],
    ["group_renamed", "Studio", "Ana renamed a group to Studio."],
    ["group_deleted", "Design", "Ana deleted the group Design."],
    ["group_member_added", "Design", "Ana added Cy to the group Design."],
    ["group_member_removed", "Design", "Ana removed Cy from the group Design."],
    ["invite_created", "guest", "Ana made an invite for a guest."],
    ["invite_link_renewed", null, "Ana made a new link for an invite."],
    ["invite_revoked", null, "Ana revoked an invite."],
    ["token_created", "read", "Ana made an API token with the scope read."],
    ["token_revoked", null, "Ana revoked an API token."],
    ["space_created", "Engineering", "Ana created the space Engineering."],
    ["space_deleted", "Engineering", "Ana deleted the space Engineering."],
    ["space_access_changed", null, "Ana changed who can open a space."],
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
    expect(Object.keys(sentences)).toHaveLength(29);
  });

  it("says so when it does not know who an entry is about", () => {
    const stranger = testId("UserId", 99);
    expect(told("member_removed", { subject: stranger })).toBe(
      "Ana removed someone who has left from the workspace.",
    );
    expect(told("member_removed", { subject: null })).toBe(
      "Ana removed someone who has left from the workspace.",
    );
  });

  it("starts with a capital, whoever it starts with", () => {
    expect(told("member_left", { subject: null })).toBe("Someone who has left left the workspace.");
  });

  it("names nobody in particular when the entry has no actor", () => {
    expect(told("invite_revoked", { actor: null })).toBe("A deleted account revoked an invite.");
  });

  it("stays a sentence when a detail is missing", () => {
    expect(told("group_created", { detail: null })).toBe("Ana created the group (no name).");
  });
});
