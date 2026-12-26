import { describe, expect, it } from "vitest";

import type { WorkspaceRole } from "@/api/types";

import { allowedRoles, atLeast } from "./roles";

const all = ["guest", "member", "admin", "owner"] as const;
const belowOwner = ["guest", "member", "admin"] as const;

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
    expect(allowedRoles(viewer, member)).toEqual(roles);
  });

  it("always offers the role the person has, when it offers any", () => {
    for (const viewer of all) {
      for (const member of all) {
        const offered = allowedRoles(viewer, member);
        if (offered.length > 0) expect(offered).toContain(member);
      }
    }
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
