import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { RecentPage } from "@/api/types";
import { writeStored } from "@/lib/storage";
import { mockApi } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { aNode, aPart, aSpace } from "@/test/pages";
import { aPerson, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";
import { mockSockets, workspaceSockets } from "@/test/socket-mock";

import { App } from "../App";
import { createAppRouter } from "./router";

const family = testId("WorkspaceId", 1);
const W = "/api/workspaces/{workspace_id}";
const kept = aNode(1, { title: "Budget" });
const gone = aNode(2, { title: "Taken away" });
const yesterday = daysFromNow(-1);
const visit = (page: typeof kept): RecentPage => ({
  page_id: page.id,
  visited_at: yesterday,
  score_milli: 1000,
});

/** The app on a browser whose disk had a copy, which was read back before anything was drawn. */
function startFromCopy() {
  // The disk is this person's, or nothing would have been read back from it.
  writeStored("person", aPerson().user_id);
  const client = freshQueryClient();
  client.setQueryData(keys.session, signedIn());
  client.setQueryData(keys.tree(family), { pages: [kept, gone], complete: true });
  client.setQueryData(keys.spaces(family), [aSpace(1, { name: "Home" })]);
  client.setQueryData(keys.recent(family), [visit(gone), visit(kept)]);
  client.setQueryData(keys.favorites(family), []);
  const sockets = mockSockets();
  // The server's tree, which the test sends when it likes.
  let send: (part: ReturnType<typeof aPart>) => void = () => undefined;
  const tree = new Promise<ReturnType<typeof aPart>>((resolve) => (send = resolve));
  const api = mockApi({
    [`GET ${W}/tree`]: () => tree,
    [`GET ${W}/spaces`]: () => [aSpace(1, { name: "Home" })],
    [`GET ${W}/recent`]: () => [visit(kept)],
    [`GET ${W}/favorites`]: () => [],
  });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/w/family"] }));
  render(<App router={router} />);
  return { client, sockets, api, send, user: userEvent.setup() };
}

it("shows the saved tree and finds its pages before the server has said anything", async () => {
  const { api, user } = startFromCopy();
  const tree = await screen.findByRole("tree", { name: "Pages" });
  expect(within(tree).getByRole("treeitem", { name: "Budget" })).toBeInTheDocument();
  expect(within(tree).getByRole("treeitem", { name: "Taken away" })).toBeInTheDocument();
  // Nobody was asked who is signed in, and nothing of the workspace either: there is no socket yet.
  expect(api.calls("GET /api/session")).toHaveLength(0);
  expect(api.calls(`GET ${W}/tree`)).toHaveLength(0);

  // The key works from the moment that this row is there: they come in one piece of code.
  await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
  await user.keyboard("{Control>}k{/Control}");
  const recent = await screen.findByRole("group", { name: "Recent" });
  expect(within(recent).getAllByRole("option")).toHaveLength(2);
});

it("drops a saved page that is gone once the server's tree is there, from every list", async () => {
  const { client, sockets, send, user } = startFromCopy();
  await screen.findByRole("treeitem", { name: "Taken away" });
  await waitFor(() => expect(sockets).toHaveLength(1));
  const [socket] = workspaceSockets(sockets);
  socket?.accept();
  socket?.deliver({ type: "ready" });
  // The saved tree stays until the whole new one is read.
  expect(screen.getByRole("treeitem", { name: "Taken away" })).toBeInTheDocument();
  send(aPart([kept]));

  await waitFor(() =>
    expect(screen.queryByRole("treeitem", { name: "Taken away" })).not.toBeInTheDocument(),
  );
  expect(screen.getByRole("treeitem", { name: "Budget" })).toBeInTheDocument();
  await waitFor(() =>
    expect(client.getQueryData<RecentPage[]>(keys.recent(family))).toEqual([visit(kept)]),
  );
  // The key works from the moment that this row is there: they come in one piece of code.
  await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
  await user.keyboard("{Control>}k{/Control}");
  const recent = await screen.findByRole("group", { name: "Recent" });
  expect(within(recent).getByRole("option")).toHaveTextContent("Budget");
  // And from the copy that goes back to the disk.
  await waitFor(
    () =>
      expect(client.getQueryData<{ pages: unknown[] }>(keys.tree(family))?.pages).toHaveLength(1),
    { timeout: 3000 },
  );
});
