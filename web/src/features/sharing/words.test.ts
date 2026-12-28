import { describe, expect, it } from "vitest";

import type { AccessSource, Group, Member } from "@/api/types";
import { testId, testTime } from "@/test/ids";

import { candidates, granteeKey, looksLikeEmail } from "./grantees";
import { levelNames, levelsFor, levelsFrom } from "./levels";
import { reasonOf } from "./sources";

describe("the names of the levels", () => {
  it("never show the server's words", () => {
    expect(levelNames).toEqual({
      view: "Can view",
      comment: "Can comment",
      edit: "Can edit",
      full: "Full access",
    });
  });

  it("stop at edit for a guest", () => {
    expect(levelsFor("guest")).toEqual(["view", "comment", "edit"]);
    expect(levelsFor("member")).toEqual(["view", "comment", "edit", "full"]);
  });

  it("start at what somebody has anyway", () => {
    expect(levelsFrom(levelsFor("member"), "comment")).toEqual(["comment", "edit", "full"]);
    expect(levelsFrom(levelsFor("guest"), "edit")).toEqual(["edit"]);
  });
});

describe("why somebody has access", () => {
  const here = { added: "Added on this page", workspace: "Family" };
  const cases: [AccessSource, string][] = [
    [{ from: "here" }, "Added on this page"],
    [
      { from: "page", page_id: testId("PageId", 2), title: "Roadmap" },
      "Inherited from the page “Roadmap”",
    ],
    [
      { from: "page", page_id: testId("PageId", 2), title: "" },
      "Inherited from an untitled page above this one",
    ],
    [{ from: "hidden_page" }, "Inherited from a page you cannot open"],
    [
      { from: "space", space_id: testId("SpaceId", 1), name: "General" },
      "Inherited from the space “General”",
    ],
    [{ from: "hidden_space" }, "Inherited from a space you cannot open"],
    [{ from: "group", group_id: testId("GroupId", 1), name: "Design" }, "Through the group Design"],
    [{ from: "everyone" }, "Through everyone in Family"],
  ];

  it.each(cases)("says where %j comes from", (source, words) => {
    expect(reasonOf(source, here)).toBe(words);
  });

  it("says in a space that somebody was added to it", () => {
    expect(reasonOf({ from: "here" }, { ...here, added: "Added to this space" })).toBe(
      "Added to this space",
    );
  });
});

function member(n: number, display_name: string, role: Member["role"] = "member"): Member {
  return {
    user_id: testId("UserId", n),
    display_name,
    email: `${display_name.toLowerCase()}@example.org`,
    role,
    joined_at: testTime("2026-11-02T09:00:00Z"),
    account: null,
  };
}

describe("who can be added", () => {
  const members = [member(1, "Ana"), member(2, "Ben"), member(4, "Gus", "guest")];
  const groups: Group[] = [
    {
      id: testId("GroupId", 1),
      name: "Design",
      member_ids: [testId("UserId", 2)],
      filling: { by: "people" },
    },
  ];
  const directory = { members, groups, everyone: "Family" };

  it("finds people by name and by address, and groups by name", () => {
    expect(candidates("be", directory, new Set()).map(({ name }) => name)).toEqual(["Ben"]);
    expect(candidates("gus@", directory, new Set()).map(({ name }) => name)).toEqual(["Gus"]);
    expect(candidates("desi", directory, new Set()).map(({ name }) => name)).toEqual(["Design"]);
  });

  it("offers everyone in the workspace by its name", () => {
    const [everyone] = candidates("famil", directory, new Set());
    expect(everyone).toMatchObject({ grantee: { kind: "everyone" }, name: "Everyone in Family" });
  });

  it("never puts everyone above a person or a group", () => {
    const withEve = { ...directory, members: [...members, member(5, "Eve")] };
    expect(candidates("eve", withEve, new Set()).map(({ name }) => name)).toEqual([
      "Eve",
      "Everyone in Family",
    ]);
  });

  it("leaves out whoever is on the list already", () => {
    const taken = new Set([granteeKey({ kind: "user", user_id: testId("UserId", 2) })]);
    expect(candidates("be", directory, taken)).toEqual([]);
  });

  it("offers nobody for an empty search", () => {
    expect(candidates("  ", directory, new Set())).toEqual([]);
  });

  it("says who is a guest and how large a group is", () => {
    expect(candidates("gus", directory, new Set())[0]).toMatchObject({ who: "guest" });
    expect(candidates("design", directory, new Set())[0]).toMatchObject({
      who: "group",
      detail: "Group · 1 member",
    });
  });

  it("searches what is known when a list did not load", () => {
    const partly = { members: undefined, groups, everyone: "Family" };
    expect(candidates("e", partly, new Set()).map(({ name }) => name)).toEqual([
      "Design",
      "Everyone in Family",
    ]);
  });

  it("knows an email address when it sees one", () => {
    expect(looksLikeEmail("dee@example.org")).toBe(true);
    expect(looksLikeEmail(" dee@example.org ")).toBe(true);
    expect(looksLikeEmail("dee@")).toBe(false);
    expect(looksLikeEmail("dee example@x.org")).toBe(false);
  });
});
