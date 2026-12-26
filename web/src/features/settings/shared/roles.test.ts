import { describe, expect, it } from "vitest";

import type { MemberAccount, WorkspaceRole } from "@/api/types";

import { allowedRoles, atLeast, ownersOf, type Owners } from "./roles";

const all = ["guest", "member", "admin", "owner"] as const;
const belowOwner = ["guest", "member", "admin"] as const;
const ownerStates = ["can_sign_in", "locked_out"] as const satisfies Owners[];

describe("allowedRoles", () => {
  // The rules of the server: only an owner grants or removes the owner role, an admin may set
  // admin, member and guest among people who are not owners, and nobody else sets anything.
  it.each<[WorkspaceRole, WorkspaceRole, readonly WorkspaceRole[]]>([
    ["owner", "owner", all],
    ["owner", "admin", all],
    ["owner", "member", all],
    ["owner", "guest", all],
    ["admin", "owner", []],
    ["admin", "admin", belowOwner],
    ["admin", "member", belowOwner],
    ["admin", "guest", belowOwner],
    ["member", "owner", []],
    ["member", "admin", []],
    ["member", "member", []],
    ["member", "guest", []],
    ["guest", "owner", []],
    ["guest", "admin", []],
    ["guest", "member", []],
    ["guest", "guest", []],
  ])("a viewer who is %s may make of someone who is %s: %j", (viewer, member, roles) => {
    expect(allowedRoles(viewer, member, "can_sign_in")).toEqual(roles);
  });

  // The one exception: a workspace whose owners are all disabled would be stuck without it.
  it.each<[WorkspaceRole, WorkspaceRole, readonly WorkspaceRole[]]>([
    ["admin", "owner", []],
    ["admin", "admin", all],
    ["admin", "member", all],
    ["admin", "guest", all],
    ["owner", "member", all],
    ["member", "member", []],
    ["member", "guest", []],
    ["guest", "member", []],
  ])("while no owner can sign in, a %s may make of a %s: %j", (viewer, member, roles) => {
    expect(allowedRoles(viewer, member, "locked_out")).toEqual(roles);
  });

  it("always offers the role the person has, when it offers any", () => {
    for (const owners of ownerStates) {
      for (const viewer of all) {
        for (const member of all) {
          const offered = allowedRoles(viewer, member, owners);
          if (offered.length > 0) expect(offered).toContain(member);
        }
      }
    }
  });
});

describe("ownersOf", () => {
  const one = (role: WorkspaceRole, account: MemberAccount | null) => ({ role, account });

  it.each<[string, { role: WorkspaceRole; account: MemberAccount | null }[], Owners]>([
    ["an owner who can sign in", [one("owner", "enabled")], "can_sign_in"],
    [
      "one of two owners disabled",
      [one("owner", "disabled"), one("owner", "enabled")],
      "can_sign_in",
    ],
    ["every owner disabled", [one("owner", "disabled"), one("admin", "enabled")], "locked_out"],
    ["no owner at all", [one("admin", "enabled")], "locked_out"],
    // A member is not told about accounts, and is offered nothing either way.
    ["accounts that are not told", [one("owner", null)], "can_sign_in"],
  ])("with %s", (_what, members, owners) => {
    expect(ownersOf(members)).toBe(owners);
  });
});

describe("atLeast", () => {
  it("orders the roles from guest to owner", () => {
    expect(atLeast("owner", "admin")).toBe(true);
    expect(atLeast("admin", "admin")).toBe(true);
    expect(atLeast("member", "admin")).toBe(false);
    expect(atLeast("guest", "member")).toBe(false);
    expect(atLeast("guest", "guest")).toBe(true);
  });
});
