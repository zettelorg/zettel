import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type {
  Comment,
  EditedThrough,
  Notification,
  NotificationAbout,
  NotificationState,
  Unread,
} from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testBlockId, testId, testTime } from "@/test/ids";
import { aNode } from "@/test/pages";
import { openApp, W } from "@/test/workspace";

const N = `${W}/notifications`;
const plan = aNode(7, { title: "Plan" });
const thread_id = testId("ThreadId", 3);

const comment = (text: string): Comment => ({
  id: testId("CommentId", 1),
  by: {
    kind: "person",
    person: { user_id: testId("UserId", 2), display_name: "Ben" },
    through: null,
  },
  said: {
    kind: "text",
    markdown: text,
    text: [
      { type: "text", text: `${text} `, marks: [] },
      { type: "mention", id: null, user_id: testId("UserId", 1) },
    ],
  },
  created_at: testTime("2026-12-20T10:00:00Z"),
  edited_at: null,
});

const told = (
  n: number,
  kind: Exclude<NotificationAbout["kind"], "page_mention">,
  text: string,
  state: NotificationState = "unread",
): Notification => ({
  id: testId("NotificationId", n),
  state,
  at: testTime("2026-12-20T10:00:00Z"),
  page: { page_id: plan.id, title: "Plan", icon: null },
  about: { kind, thread_id, comment: comment(text) },
});

/** A mention in the text of the page, which has no words of its own to show. */
const mentioned = (n: number, through: EditedThrough | null): Notification => ({
  ...told(n, "reply", ""),
  about: {
    kind: "page_mention",
    mention_id: testBlockId("m-1"),
    by: { kind: "person", person: { user_id: testId("UserId", 2), display_name: "Ben" }, through },
  },
});

/** A server with an inbox, newest first, that does what it is told with it. */
function inbox(begins: Notification[]) {
  const store = { all: begins, size: 50 };
  const count = (): Unread => ({
    count: "exactly",
    unread: store.all.filter(({ state }) => state === "unread").length,
  });
  const set = (which: (one: Notification) => boolean, state: NotificationState) => {
    store.all = store.all.map((one) => (which(one) ? { ...one, state } : one));
    return count();
  };
  const handlers: MockHandlers = {
    [`GET ${N}`]: ({ query }) => {
      const { state, after } = query;
      const all = store.all.filter((one) => state === undefined || one.state === state);
      const from = after === undefined ? 0 : all.findIndex(({ id }) => id === after) + 1;
      const items = all.slice(from, from + store.size);
      const last = items.at(-1);
      const isLast = last === undefined || last.id === all.at(-1)?.id;
      return {
        items,
        next: isLast ? null : last.id,
        named: { people: [{ user_id: testId("UserId", 1), display_name: "Ana" }], pages: [] },
      };
    },
    [`GET ${N}/count`]: count,
    [`PUT ${N}/read`]: ({ body }) => set(({ id }) => id <= body.through, "read"),
    [`PUT ${N}/{notification_id}/state`]: ({ path, body }) =>
      set(({ id }) => id === path.notification_id, body.state),
  };
  return { store, handlers };
}

const three = () => [
  told(3, "comment_mention", "Look at this,"),
  told(2, "reply", "Yes,"),
  told(1, "page_comment", "Which one,", "read"),
];

const open = (server: ReturnType<typeof inbox>, more: MockHandlers = {}) =>
  openApp({ pages: [plan], at: "/w/family/inbox", more: { ...server.handlers, ...more } });

const link = (name: RegExp) => screen.findByRole("link", { name });

describe("the inbox in the sidebar", () => {
  it("shows how much is unread, and follows what the server says without a reload", async () => {
    const server = inbox(three());
    const { say } = await openApp({ pages: [plan], more: server.handlers });
    expect(await link(/^Inbox 2 unread$/)).toHaveAttribute("href", "/w/family/inbox");
    server.store.all = [told(4, "reply", "Now,"), ...server.store.all];
    act(() => say({ type: "inbox_changed" }));
    expect(await link(/^Inbox 3 unread$/)).toBeInTheDocument();
  });

  it("shows no number while nothing is unread, and says when there are more than are counted", async () => {
    const server = inbox([]);
    const { say, api } = await openApp({ pages: [plan], more: server.handlers });
    expect(await link(/^Inbox$/)).toBeInTheDocument();
    api.mock({ [`GET ${N}/count`]: () => ({ count: "more_than", unread: 99 }) });
    act(() => say({ type: "inbox_changed" }));
    expect(await link(/^Inbox 99\+ unread$/)).toBeInTheDocument();
  });
});

describe("the list of what somebody was told", () => {
  it("says who did what where, and what they said, as one link to the thread", async () => {
    await open(inbox(three()));
    const mention = await link(/mentioned you on/);
    expect(mention).toHaveAccessibleName(/^Unread: Ben mentioned you on Plan/);
    expect(mention).toHaveTextContent("Look at this, @Ana");
    expect(mention.getAttribute("href")).toMatch(new RegExp(`/p/plan-\\w+#thread=${thread_id}$`));
    expect(await link(/answered on Plan/)).toBeInTheDocument();
    expect(await link(/^Ben commented on Plan/)).toBeInTheDocument();
  });

  it("leads to a mention in the text, and says which program wrote it", async () => {
    await open(inbox([mentioned(2, { kind: "mcp", token: null }), mentioned(1, null)]));
    const byProgram = await link(/^Unread: Ben through an AI assistant mentioned you on Plan/);
    expect(byProgram.getAttribute("href")).toMatch(/\/p\/plan-\w+#mention=m-1$/);
    expect(await link(/^Unread: Ben mentioned you on Plan/)).toBeInTheDocument();
  });

  it("marks one as read, and as unread again, where it stands", async () => {
    const server = inbox(three());
    const { user } = await open(server);
    const list = within(await screen.findByRole("list", { name: "Inbox" }));
    const [first] = list.getAllByRole("listitem");
    if (first === undefined) throw new Error("no row");
    await user.click(within(first).getByRole("button", { name: "Mark as read" }));
    expect(await link(/^Inbox 1 unread$/)).toBeInTheDocument();
    expect(await link(/^Ben mentioned you on/)).toBeInTheDocument();
    await user.click(await within(first).findByRole("button", { name: "Mark as unread" }));
    expect(await link(/^Inbox 2 unread$/)).toBeInTheDocument();
    expect(server.store.all[0]?.state).toBe("unread");
  });

  it("marks as read what is followed", async () => {
    const server = inbox(three());
    const { user, router } = await open(server);
    await user.click(await link(/mentioned you on/));
    await waitFor(() => expect(router.state.location.pathname).toMatch(/\/p\/plan-/));
    await waitFor(() => expect(server.store.all[0]?.state).toBe("read"));
  });

  it("marks all as read up to the newest that is shown, and no newer one", async () => {
    const server = inbox(three());
    const { user, api } = await open(server);
    const all = await screen.findByRole("button", { name: "All as read" });
    // It came after the list was read, and nobody has said so yet.
    server.store.all = [told(4, "reply", "Now,"), ...server.store.all];
    await user.click(all);
    expect(await link(/^Inbox 1 unread$/)).toBeInTheDocument();
    expect(api.calls(`PUT ${N}/read`)[0]?.body).toEqual({ through: testId("NotificationId", 3) });
  });

  it("lists what is unread by itself, and the focus goes on from a row that leaves it", async () => {
    const { user } = await open(
      inbox([told(5, "reply", "Five,"), told(4, "reply", "Four,"), ...three()]),
    );
    await user.click(await screen.findByRole("button", { name: "Unread only" }));
    const list = await screen.findByRole("list", { name: "Unread" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(4);
    // The second one goes, and the focus is on the one that stands in its place, not on the first.
    within(list).getAllByRole("button", { name: "Mark as read" })[1]?.focus();
    await user.keyboard("{Enter}");
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(3));
    expect(await link(/Look at this/)).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "All as read" }));
    expect(await screen.findByText("You have read everything")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Unread only" })).toHaveFocus());
  });

  it("leaves the focus where the person has gone, whatever arrives or leaves then", async () => {
    const server = inbox(three());
    const { user, say } = await open(server);
    await user.click(await screen.findByRole("button", { name: "Unread only" }));
    const list = await screen.findByRole("list", { name: "Unread" });
    (await link(/Look at this/)).focus();
    await user.click(screen.getByText(/^What people told you/));
    const { activeElement: here } = document;
    expect(list).not.toContainElement(here instanceof HTMLElement ? here : null);
    // The row that had it goes, and another one comes.
    server.store.all = [told(6, "reply", "Now,"), ...three().slice(1)];
    act(() => say({ type: "inbox_changed" }));
    await link(/Now,/);
    await waitFor(() => expect(within(list).queryByText(/Look at this/)).not.toBeInTheDocument());
    expect(document.activeElement).toBe(here);
  });

  it("goes on with what is older when it is asked, with the focus on the first of it", async () => {
    const server = inbox([told(4, "reply", "Four,"), ...three()]);
    server.store.size = 2;
    const { user } = await open(server);
    await link(/Four,/);
    expect(screen.queryByRole("link", { name: /answered on Plan.*Yes,/ })).not.toBeInTheDocument();
    screen.getByRole("button", { name: "Show older" }).focus();
    await user.keyboard("{Enter}");
    expect(await link(/commented on/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Show older" })).not.toBeInTheDocument();
    await waitFor(async () => expect(await link(/Yes,/)).toHaveFocus());
  });

  it("shows two quick marks from the press on, whatever answer comes in between", async () => {
    const server = inbox(three());
    const [one, two] = [deferred(), deferred()];
    const waits = [one, two];
    const { user, say } = await open(server, {
      [`PUT ${N}/{notification_id}/state`]: async (call) => {
        const answer = server.handlers[`PUT ${N}/{notification_id}/state`];
        await waits.shift()?.promise;
        return answer?.(call) ?? apiFailure("internal");
      },
    });
    const list = within(await screen.findByRole("list", { name: "Inbox" }));
    const unread = () => list.queryAllByRole("button", { name: "Mark as read" }).length;
    await user.click(list.getAllByRole("button", { name: "Mark as read" })[0] ?? document.body);
    await user.click(list.getAllByRole("button", { name: "Mark as read" })[0] ?? document.body);
    const seen: number[] = [];
    const watch = new MutationObserver(() => seen.push(unread()));
    watch.observe(document.body, { attributes: true, childList: true, subtree: true });
    expect(unread()).toBe(0);
    one.resolve();
    expect(await link(/^Inbox 1 unread$/)).toBeInTheDocument();
    act(() => say({ type: "inbox_changed" }));
    two.resolve();
    expect(await link(/^Inbox$/)).toBeInTheDocument();
    watch.disconnect();
    expect(new Set(seen)).toEqual(new Set([0]));
  });

  it("keeps a mark that the server has taken when the list cannot be read again, in every list", async () => {
    const server = inbox(three());
    const state = { isDown: false };
    const { user } = await open(server, {
      [`GET ${N}`]: (call) => {
        const answer = server.handlers[`GET ${N}`];
        return state.isDown || answer === undefined ? apiFailure("internal") : answer(call);
      },
    });
    const press = async (name: string) =>
      user.click((await screen.findAllByRole("button", { name }))[0] ?? document.body);
    // Both lists are here.
    await press("Unread only");
    await screen.findByRole("list", { name: "Unread" });
    await press("Unread only");
    await screen.findByRole("list", { name: "Inbox" });
    state.isDown = true;
    await press("Mark as read");
    expect(await link(/^Inbox 1 unread$/)).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getAllByRole("button", { name: "Mark as read" })).toHaveLength(1),
    );
    await press("All as read");
    expect(await link(/^Inbox$/)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("button", { name: "Mark as read" })).toBeNull());
    await press("Unread only");
    expect(screen.queryByRole("button", { name: "Mark as read" })).toBeNull();
  });

  it("takes back a mark that the server refuses, also when the list cannot be read again", async () => {
    const server = inbox(three());
    const state = { isDown: false };
    const { user } = await open(server, {
      [`GET ${N}`]: (call) => {
        const answer = server.handlers[`GET ${N}`];
        return state.isDown || answer === undefined ? apiFailure("internal") : answer(call);
      },
      [`PUT ${N}/{notification_id}/state`]: () => apiFailure("forbidden"),
    });
    const list = within(await screen.findByRole("list", { name: "Inbox" }));
    const unread = () => list.queryAllByRole("button", { name: "Mark as read" });
    state.isDown = true;
    await user.click(unread()[0] ?? document.body);
    await waitFor(() => expect(unread()).toHaveLength(2));
  });

  it("leaves what was pressed last, one after the other, however slow the first answer is", async () => {
    const server = inbox(three());
    const first = deferred();
    const waits = [first];
    const { user, api } = await open(server, {
      [`PUT ${N}/{notification_id}/state`]: async (call) => {
        await waits.shift()?.promise;
        return (
          server.handlers[`PUT ${N}/{notification_id}/state`]?.(call) ?? apiFailure("internal")
        );
      },
    });
    const row = (await link(/Look at this/)).closest("li") ?? document.body;
    const sent = () => api.calls(`PUT ${N}/{notification_id}/state`).length;
    await user.click(within(row).getByRole("button", { name: "Mark as read" }));
    await user.click(await within(row).findByRole("button", { name: "Mark as unread" }));
    await user.click(screen.getByRole("button", { name: "All as read" }));
    await user.click(await within(row).findByRole("button", { name: "Mark as unread" }));
    expect(sent()).toBe(1);
    expect(api.calls(`PUT ${N}/read`)).toHaveLength(0);
    first.resolve();
    await waitFor(() => expect(sent()).toBe(3));
    expect(await link(/^Inbox 1 unread$/)).toBeInTheDocument();
    expect(server.store.all.map(({ state }) => state)).toEqual(["unread", "read", "read"]);
  });

  it("shows a mark that is on its way also to whoever has left the inbox and comes back", async () => {
    const server = inbox(three());
    const answer = deferred();
    const { user } = await open(server, {
      [`PUT ${N}/{notification_id}/state`]: async (call) => {
        await answer.promise;
        return (
          server.handlers[`PUT ${N}/{notification_id}/state`]?.(call) ?? apiFailure("internal")
        );
      },
    });
    const row = async () => (await link(/Look at this/)).closest("li") ?? document.body;
    await user.click(within(await row()).getByRole("button", { name: "Mark as read" }));
    await user.click(await link(/^Home$/));
    await waitFor(() => expect(screen.queryByRole("list", { name: "Inbox" })).toBeNull());
    await user.click(await link(/^Inbox/));
    expect(
      await within(await row()).findByRole("button", { name: "Mark as unread" }),
    ).toBeInTheDocument();
    answer.resolve();
    expect(await link(/^Inbox 1 unread$/)).toBeInTheDocument();
  });

  it("says what it is for while it is empty, and when it could not be loaded", async () => {
    const server = inbox([]);
    let isDown = true;
    const { user } = await open(server, {
      [`GET ${N}`]: () =>
        isDown
          ? apiFailure("not_found")
          : { items: [], next: null, named: { people: [], pages: [] } },
    });
    expect(await screen.findByText("Could not load the inbox")).toBeInTheDocument();
    isDown = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Nothing here yet")).toBeInTheDocument();
  });
});
