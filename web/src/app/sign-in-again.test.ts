import { waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openWorkspaceEvents, type EventHandlers } from "@/api/events";
import { keys } from "@/api/keys";
import { closeAllBodies, prefetchBody } from "@/editor";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { testId } from "@/test/ids";
import { freshQueryClient } from "@/test/render-app";
import { whenTestEnds } from "@/test/rest";
import { mockSockets } from "@/test/socket-mock";

import { queryClient } from "./query-client";
import { completeSignIn, watchPerson } from "./session";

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
      spaces_changed: ignore,
      members_changed: ignore,
      workspace_changed: ignore,
      favorites_changed: ignore,
      tags_changed: ignore,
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
