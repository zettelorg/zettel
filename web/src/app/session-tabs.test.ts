import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { openWorkspaceEvents, type EventHandlers } from "@/api/events";
import { BodyQuestions } from "@/editor";
import { keys } from "@/api/keys";
import { leaveFor, reload } from "@/lib/leave";
import { readStored, writeStored } from "@/lib/storage";
import { mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";
import { pause } from "@/test/rest";
import { mockSockets } from "@/test/socket-mock";

import { claimBrowser, diskOwner } from "./erase";
import { queryClient } from "./query-client";
import { completeSignIn, sessionQuery, signOut, watchPerson } from "./session";
import { signInPrompt } from "./sign-in-prompt";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const bob = aPerson({ user_id: testId("UserId", 2), display_name: "Bob" });
const bobsSession = () => ({ state: "authenticated", me: bob }) as const;

beforeEach(() => {
  freshQueryClient();
  vi.mocked(leaveFor).mockReset();
  vi.mocked(reload).mockReset();
});

describe("other tabs", () => {
  let stop: () => void;
  let otherTab: BroadcastChannel;
  const heard = vi.fn();
  beforeEach(() => {
    stop = watchPerson();
    heard.mockClear();
    otherTab = new BroadcastChannel("zettel");
    otherTab.addEventListener("message", ({ data }: MessageEvent<unknown>) => void heard(data));
    queryClient.setQueryData(keys.session, signedIn());
    queryClient.setQueryData(["x"], 1);
  });
  afterEach(() => stop());

  it("hear of a sign-out and of a sign-in", async () => {
    mockApi({ "POST /api/auth/logout": () => null });
    await signOut();
    expect(heard).toHaveBeenLastCalledWith({ person: null });
    await completeSignIn(bob);
    expect(heard).toHaveBeenLastCalledWith({ person: bob.user_id });
  });

  it("sign out with the one that did, and do not sign in again by themselves", async () => {
    otherTab.postMessage({ person: null });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out"));
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(heard).not.toHaveBeenCalled();
  });

  it("start again when someone else signed in", async () => {
    otherTab.postMessage({ person: bob.user_id });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
  });

  it("leave alone what the new person has saved since", async () => {
    await claimBrowser(bob);
    writeStored("last-workspace", "bobs");
    otherTab.postMessage({ person: bob.user_id });
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    expect(queryClient.getQueryCache().getAll()).toEqual([]);
    expect(readStored("last-workspace")).toBe("bobs");
  });

  // A single sign-on provider leads back to a new page, which never calls completeSignIn.
  it("hear of a sign-in that only shows in the session", async () => {
    await claimBrowser(aPerson());
    freshQueryClient();
    mockApi({ "GET /api/session": bobsSession });
    await queryClient.query(sessionQuery);
    expect(heard).toHaveBeenCalledExactlyOnceWith({ person: bob.user_id });
  });

  it("hear of the same person too, who may have signed in again at a provider", async () => {
    await claimBrowser(aPerson());
    freshQueryClient();
    mockApi({ "GET /api/session": () => signedIn() });
    await queryClient.query(sessionQuery);
    expect(heard).toHaveBeenCalledExactlyOnceWith({ person: aPerson().user_id });
  });

  // Every page that loads says who it is for. Tabs that answered would never stop.
  it("take no notice of the same person while they do not ask for a sign-in", () => {
    otherTab.postMessage({ person: aPerson().user_id });
    expect(queryClient.getQueryState(["x"])?.isInvalidated).toBe(false);
    expect(leaveFor).not.toHaveBeenCalled();
    expect(heard).not.toHaveBeenCalled();
  });

  it("close their dialog when the same person signed in again", async () => {
    signInPrompt.open();
    otherTab.postMessage({ person: aPerson().user_id });
    await waitFor(() => expect(signInPrompt.isOpen()).toBe(false));
    expect(queryClient.getQueryState(["x"])?.isInvalidated).toBe(true);
    expect(leaveFor).not.toHaveBeenCalled();
  });

  it("stay where they are when nobody was signed in there, and ask anew when they move on", () => {
    queryClient.setQueryData(keys.session, { state: "anonymous" });
    otherTab.postMessage({ person: null });
    otherTab.postMessage({ person: bob.user_id });
    otherTab.postMessage("from another version");
    expect(leaveFor).not.toHaveBeenCalled();
    expect(queryClient.getQueryState(keys.session)?.isInvalidated).toBe(true);
  });

  const back = () => window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true }));
  const expectReload = () => {
    expect(reload).toHaveBeenCalledOnce();
    expect(document.documentElement.hidden).toBe(true);
    document.documentElement.hidden = false;
  };

  it("show nothing old when Back brings back a page whose person has left", async () => {
    await claimBrowser(aPerson());
    back();
    expect(reload).not.toHaveBeenCalled();
    await claimBrowser(bob);
    back();
    expectReload();
  });

  it("ask anew when Back brings back a login page and someone has signed in since", async () => {
    queryClient.setQueryData(keys.session, { state: "anonymous" });
    await claimBrowser(bob);
    back();
    expect(reload).not.toHaveBeenCalled();
    expect(queryClient.getQueryState(keys.session)?.isInvalidated).toBe(true);
  });

  it("show nothing old when Back brings back the very page that signed out", async () => {
    mockApi({ "POST /api/auth/logout": () => null });
    await signOut();
    back();
    expectReload();
  });
});

describe("signing out while another tab has something unsaved", () => {
  let stop: () => void;
  let otherTab: BroadcastChannel;
  /** What the other tab says it has, whenever it is asked. */
  let has = { pages: 1, uploads: 0 };
  let asked = 0;

  beforeEach(async () => {
    stop = watchPerson();
    has = { pages: 1, uploads: 0 };
    asked = 0;
    otherTab = new BroadcastChannel("zettel");
    otherTab.addEventListener("message", ({ data }: MessageEvent<Record<string, unknown>>) => {
      if (data["is"] !== "ask") return;
      asked += 1;
      otherTab.postMessage({
        is: "answer",
        tab: "other",
        to: data["tab"],
        question: data["question"],
        work: has,
      });
    });
    otherTab.postMessage({ is: "roll", tab: "other", says: "hello" });
    queryClient.setQueryData(keys.session, signedIn());
    await pause(20);
  });
  afterEach(() => {
    stop();
    otherTab.close();
  });

  it("waits, and signs out by itself once that tab has saved", async () => {
    const api = mockApi({ "POST /api/auth/logout": () => null });
    const signedOut = signOut();
    await waitFor(() => expect(asked).toBeGreaterThan(0));
    await pause(100);
    // Nobody is signed out while the other tab still has its words.
    expect(api.calls("POST /api/auth/logout")).toHaveLength(0);
    expect(leaveFor).not.toHaveBeenCalled();
    has = { pages: 0, uploads: 0 };
    await signedOut;
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/login?signed_out");
  });

  it("does not wait for a tab that has nothing", async () => {
    has = { pages: 0, uploads: 0 };
    const api = mockApi({ "POST /api/auth/logout": () => null });
    const before = Date.now();
    await signOut();
    expect(Date.now() - before).toBeLessThan(900);
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
  });
});

describe("somebody else signs in while another tab has something unsaved", () => {
  let stop: () => void;
  let otherTab: BroadcastChannel;

  beforeEach(async () => {
    stop = watchPerson();
    otherTab = new BroadcastChannel("zettel");
    otherTab.addEventListener("message", ({ data }: MessageEvent<Record<string, unknown>>) => {
      if (data["is"] !== "ask") return;
      const work = { pages: 1, uploads: 0 };
      otherTab.postMessage({
        is: "answer",
        tab: "t",
        to: data["tab"],
        question: data["question"],
        work,
      });
    });
    otherTab.postMessage({ is: "roll", tab: "t", says: "hello" });
    render(createElement(BodyQuestions));
    await pause(20);
  });
  afterEach(() => {
    stop();
    otherTab.close();
  });

  it("asks first, and takes the sign-in back when the person does not go on", async () => {
    const api = mockApi({ "POST /api/auth/logout": () => null });
    // On the page for signing in: nobody is known here, and the other tab has Ana's words.
    void completeSignIn(bob);
    const dialog = await screen.findByRole("dialog", {
      name: "Changes of somebody else are not saved",
    });
    expect(dialog).toHaveTextContent(
      "Another tab of this browser has changes that are not saved yet.",
    );
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Not now" }));
    await waitFor(() => expect(reload).toHaveBeenCalled());
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
    // Nobody was told that Bob is here: the other tab keeps what it has.
    expect(queryClient.getQueryData(keys.session)).toBeUndefined();
  });

  it("signs in when the person says so, and the other tab hears who is here now", async () => {
    const heard = vi.fn();
    otherTab.addEventListener("message", ({ data }: MessageEvent<unknown>) => void heard(data));
    const signedIn = completeSignIn(bob);
    const dialog = await screen.findByRole("dialog", {
      name: "Changes of somebody else are not saved",
    });
    await userEvent
      .setup()
      .click(within(dialog).getByRole("button", { name: "Sign in, and drop them" }));
    await signedIn;
    expect(heard).toHaveBeenCalledWith({ person: bob.user_id });
    expect(reload).not.toHaveBeenCalled();
  });
});

describe("an answer that is out of date when it arrives", () => {
  let stop: () => void;
  let otherTab: BroadcastChannel;
  const heard = vi.fn();
  beforeEach(() => {
    stop = watchPerson();
    heard.mockClear();
    otherTab = new BroadcastChannel("zettel");
    otherTab.addEventListener("message", ({ data }: MessageEvent<unknown>) => void heard(data));
  });
  afterEach(() => stop());

  /** The first answer is Ana's. Before it arrives, `meanwhile` happens. The next one is Bob's. */
  function slowAnswer(meanwhile: () => Promise<void> | void) {
    const api = mockApi({
      "GET /api/session": async () => {
        api.mock({ "GET /api/session": bobsSession });
        await meanwhile();
        return signedIn();
      },
    });
    return api;
  }
  const bobSignsIn = async () => {
    await claimBrowser(bob);
    writeStored("last-workspace", "bobs");
  };

  it.each([
    ["after the other tab's message", true],
    ["even before that message", false],
  ])("does not touch the data of who signed in meanwhile, %s", async (_when, told) => {
    await claimBrowser(aPerson());
    slowAnswer(async () => {
      await bobSignsIn();
      if (told) otherTab.postMessage({ person: bob.user_id });
    });
    expect(await queryClient.query(sessionQuery)).toEqual(bobsSession());
    expect(readStored("last-workspace")).toBe("bobs");
    expect(diskOwner()).toBe(bob.user_id);
    expect(heard).toHaveBeenCalledExactlyOnceWith({ person: bob.user_id });
  });

  it("is asked for again when storage says nothing but a message does", async () => {
    vi.spyOn(Storage.prototype, "getItem").mockReturnValue(null);
    slowAnswer(() => otherTab.postMessage({ person: bob.user_id }));
    expect(await queryClient.query(sessionQuery)).toEqual(bobsSession());
  });

  it("is not announced when the news comes while the disk is being erased", async () => {
    slowAnswer(() => undefined);
    let told = false;
    const open = () => {
      if (!told) otherTab.postMessage({ person: bob.user_id });
      told = true;
      throw new DOMException("no database", "SecurityError");
    };
    vi.stubGlobal("indexedDB", { open });
    expect(await queryClient.query(sessionQuery)).toEqual(bobsSession());
    expect(heard).toHaveBeenCalledExactlyOnceWith({ person: bob.user_id });
  });

  it("does not take in someone who has just been replaced in another tab", async () => {
    queryClient.setQueryData(keys.session, { state: "anonymous" });
    const open = () => {
      otherTab.postMessage({ person: bob.user_id });
      throw new DOMException("no database", "SecurityError");
    };
    vi.stubGlobal("indexedDB", { open });
    await completeSignIn(aPerson());
    expect(heard).not.toHaveBeenCalled();
    expect(queryClient.getQueryData(keys.session)).toEqual({ state: "anonymous" });

    vi.unstubAllGlobals();
    mockApi({ "GET /api/session": bobsSession });
    expect(await queryClient.query(sessionQuery)).toEqual(bobsSession());
  });

  it("is good enough when the news agrees with it", async () => {
    const api = slowAnswer(() => otherTab.postMessage({ person: aPerson().user_id }));
    expect(await queryClient.query(sessionQuery)).toEqual(signedIn());
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("does not ask to sign in again someone who just has", async () => {
    const api = mockApi({
      "GET /api/session": async () => {
        api.mock({ "GET /api/session": () => signedIn() });
        await completeSignIn(aPerson());
        return { state: "anonymous" };
      },
    });
    expect(await queryClient.query(sessionQuery)).toEqual(signedIn());
    expect(api.calls("GET /api/session")).toHaveLength(2);
    expect(signInPrompt.isOpen()).toBe(false);
  });

  it("changes nothing on a page that is about to go", async () => {
    await claimBrowser(aPerson());
    queryClient.setQueryData(keys.session, signedIn());
    otherTab.postMessage({ person: null });
    await waitFor(() => expect(leaveFor).toHaveBeenCalled());
    const api = mockApi({ "GET /api/session": bobsSession });
    queryClient.query(sessionQuery).catch(() => undefined);
    await waitFor(() => expect(api.calls("GET /api/session")).toHaveLength(1));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(queryClient.getQueryData(keys.session)).toBeUndefined();
    expect(diskOwner()).toBeNull();
    expect(heard).not.toHaveBeenCalled();
  });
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
