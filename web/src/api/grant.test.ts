import { expect, it } from "vitest";

import { testId } from "@/test/ids";

import { sayGrant, type Grant } from "./grant";

const [user_id, group_id] = [testId("UserId", 1), testId("GroupId", 2)];

it.each<[Grant, object]>([
  [
    { grantee: { kind: "everyone" }, level: "view" },
    { everyone: true, level: "view" },
  ],
  [
    { grantee: { kind: "user", user_id }, level: "none" },
    { user_id, level: "none" },
  ],
  [
    { grantee: { kind: "group", group_id }, level: "full" },
    { group_id, level: "full" },
  ],
])("says %j in the words of a request", (grant, said) => {
  expect(sayGrant(grant)).toEqual(said);
});
