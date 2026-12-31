import { act, render } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import type * as Query from "@tanstack/react-query";

import type { PresentPerson } from "@/api/types";
import type * as Editor from "@/editor";
import { testId } from "@/test/ids";

const ben: PresentPerson = { user_id: testId("UserId", 2), name: "Ben", color: 1 };
const seen: { here: readonly PresentPerson[] } = { here: [ben] };

vi.mock("@/editor", async (load) => ({
  ...(await load<typeof Editor>()),
  usePresence: () => seen.here,
}));
vi.mock("@/features/comments", () => ({ useNamedInComments: () => NOBODY }));
vi.mock("@/app/session", () => ({
  useMe: () => ({ user_id: testId("UserId", 1), display_name: "Ana" }),
  useWorkspace: () => ({ id: testId("WorkspaceId", 1), role: "guest" }),
}));
vi.mock("@tanstack/react-query", async (load) => ({
  ...(await load<typeof Query>()),
  useQuery: () => ({ data: undefined }),
}));
const NOBODY: readonly never[] = [];

it("keeps the name of somebody whom a guest has seen, and offers them no longer once they are gone", async () => {
  const { usePeople } = await import("./people");
  const last: { people: ReturnType<typeof usePeople> | null } = { people: null };
  function Page() {
    const people = usePeople(testId("PageId", 1));
    // What the editor holds is this object, for as long as the page is shown.
    last.people = people;
    return null;
  }
  const { rerender } = render(<Page />);
  expect(last.people?.search("").map(({ name }) => name)).toEqual(["Ana", "Ben"]);
  seen.here = [];
  act(() => rerender(<Page />));
  expect(last.people?.search("").map(({ name }) => name)).toEqual(["Ana"]);
  expect(last.people?.find(ben.user_id)).toBe("Ben");
});
