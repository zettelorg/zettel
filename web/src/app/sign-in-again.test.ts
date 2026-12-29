import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createElement } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openWorkspaceEvents, type EventHandlers } from "@/api/events";
import { keys } from "@/api/keys";
import { BodyQuestions, closeAllBodies, prefetchBody } from "@/editor";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { leaveFor, reload } from "@/lib/leave";
import { mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { freshQueryClient } from "@/test/render-app";
import { settle, whenTestEnds } from "@/test/rest";
import { mockSockets } from "@/test/socket-mock";

import { claimBrowser } from "./erase";
import { STAYED_AFTER_MS } from "./pages-closed";
import { queryClient } from "./query-client";
import { completeSignIn, sessionQuery, watchPerson } from "./session";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

beforeEach(() => {
  freshQueryClient();
});

describe("live updates after signing in again", () => {
  it("go on, whether it happened here or in another tab, and whether or not the dialog was open", async () => {
    const stop = watchPerson();
    const sockets = mockSockets();
    const ignore = () => undefined;
    const on: EventHandlers = {
      ready: ignore,
      resync: ignore,
      pages_changed: ignore,
      pages_removed: ignore,
      tree_changed: ignore,
      access_changed: ignore,
      inbox_changed: ignore,
      spaces_changed: ignore,
      members_changed: ignore,
      workspace_changed: ignore,
      favorites_changed: ignore,
      tags_changed: ignore,
      values_changed: ignore,
      properties_changed: ignore,
      closed: ignore,
    };
    queryClient.setQueryData(keys.session, signedIn());
    const events = openWorkspaceEvents(aWorkspace().id, on);
    sockets[0]?.accept();
    sockets[0]?.drop(4401);
    await completeSignIn(aPerson());
    expect(sockets).toHaveLength(2);

    sockets[1]?.accept();
    sockets[1]?.drop(4401);
    new BroadcastChannel("zettel").postMessage({ person: aPerson().user_id });
    expect(sockets).toHaveLength(3);
    events.close();
    stop();
  });
});

describe("the text of pages after signing in again", () => {
  it("goes on, whether it happened here or in another tab, and whether or not the dialog was open", async () => {
    const opened = mockSockets();
    const sockets = () => opened.filter(({ url }) => url.endsWith("/socket"));
    const otherTab = new BroadcastChannel("zettel");
    queryClient.setQueryData(keys.session, signedIn());
    whenTestEnds(() => closeAllBodies());
    prefetchBody(aWorkspace().id, testId("PageId", 10));
    await waitFor(() => {
      expect(sockets()).toHaveLength(1);
    });

    // Nobody listens yet: the page waits for a sign-in, and no dialog is open.
    sockets()[0]?.drop(4401);
    const stop = watchPerson();
    otherTab.postMessage({ person: aPerson().user_id });
    await waitFor(() => {
      expect(sockets()).toHaveLength(2);
    });

    sockets()[1]?.drop(4401);
    await completeSignIn(aPerson());
    expect(sockets()).toHaveLength(3);

    sockets()[2]?.drop(4401);
    otherTab.postMessage({ person: aPerson().user_id });
    await waitFor(() => {
      expect(sockets()).toHaveLength(4);
    });
    stop();
  });
});

describe("somebody signs in on a page that knows nobody, while another tab has unsaved words", () => {
  /** The other tab says that it has a page with words that are not saved. */
  function tabWithWork(): BroadcastChannel {
    const tab = new BroadcastChannel("zettel");
    tab.addEventListener("message", ({ data }: MessageEvent<Record<string, unknown>>) => {
      if (data["is"] !== "ask") return;
      const work = { pages: 1, uploads: 0 };
      tab.postMessage({
        is: "answer",
        tab: "t",
        to: data["tab"],
        question: data["question"],
        work,
      });
    });
    tab.postMessage({ is: "roll", tab: "t", says: "hello" });
    whenTestEnds(() => tab.close());
    return tab;
  }

  it("is not asked about them when the browser was theirs: the words are their own", async () => {
    const stop = watchPerson();
    const tab = tabWithWork();
    const told: unknown[] = [];
    tab.addEventListener("message", ({ data }: MessageEvent<unknown>) => told.push(data));
    // Her session ended. The note of whose data is here stays until somebody signs out.
    await claimBrowser(aPerson());
    render(createElement(BodyQuestions));
    await settle();
    await completeSignIn(aPerson());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(queryClient.getQueryData(keys.session)).toEqual(signedIn());
    // The tab with her words hears that she is back, and saves them.
    await waitFor(() => expect(told).toContainEqual({ person: aPerson().user_id }));
    stop();
  });

  it("keeps what is here while that question is open, whatever another tab says about who is signed in", async () => {
    vi.mocked(leaveFor).mockReset();
    vi.mocked(reload).mockReset();
    const eve = aPerson({ user_id: testId("UserId", 2), display_name: "Eve" });
    const api = mockApi({
      "POST /api/auth/logout": () => null,
      "GET /api/session": () => signedIn(eve),
    });
    const stop = watchPerson();
    const tab = tabWithWork();
    // The clock goes as ever, and a test can put it forward.
    vi.useFakeTimers({ shouldAdvanceTime: true });
    whenTestEnds(() => vi.useRealTimers());
    // Ana's page, with her words, and Eve signs in through the dialog on it.
    queryClient.setQueryData(keys.session, signedIn());
    render(createElement(BodyQuestions));
    await settle();
    void completeSignIn(eve);
    const dialog = await screen.findByRole("dialog", {
      name: "Changes of somebody else are not saved",
    });
    // A tab that was opened meanwhile says that the browser is Eve's.
    tab.postMessage({ person: eve.user_id });
    await settle();
    expect(leaveFor).not.toHaveBeenCalled();
    expect(queryClient.getQueryData(keys.session)).toEqual(signedIn());
    // The same when this page asks the server who is signed in, and hears that it is Eve.
    void queryClient.query({ ...sessionQuery, staleTime: 0 }).catch(() => undefined);
    await settle();
    expect(api.calls("GET /api/session")).toHaveLength(1);
    expect(leaveFor).not.toHaveBeenCalled();
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Not now" }));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    // Also after the answer, until the page is loaded anew.
    tab.postMessage({ person: eve.user_id });
    await settle();
    expect(leaveFor).not.toHaveBeenCalled();
    // The browser asked whether to leave, and she stayed: the page hears the news again, and goes.
    await vi.advanceTimersByTimeAsync(STAYED_AFTER_MS);
    tab.postMessage({ person: eve.user_id });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    stop();
  });

  it("is asked when the browser was somebody else's", async () => {
    const stop = watchPerson();
    tabWithWork();
    await claimBrowser(aPerson({ user_id: testId("UserId", 2) }));
    render(createElement(BodyQuestions));
    await settle();
    void completeSignIn(aPerson());
    expect(
      await screen.findByRole("dialog", { name: "Changes of somebody else are not saved" }),
    ).toBeInTheDocument();
    stop();
  });
});
