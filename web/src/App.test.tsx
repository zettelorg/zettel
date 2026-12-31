import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { listOf } from "@/test/lists";

import { keys } from "./api/keys";
import type { PendingConnection } from "./api/types";
import { completeSignIn, signOut } from "./app/session";
import { signInPrompt } from "./app/sign-in-prompt";
import { apiFailure, mockApi } from "./test/api-mock";
import { testId, testSlug } from "./test/ids";
import { aPerson, aWorkspace, signedIn } from "./test/people";
import { renderApp } from "./test/render-app";
import { emptySettings } from "./test/settings";
import { aPage, emptySharing } from "./test/sharing";
import { passwordOnly } from "./test/sign-in";
import { mockSockets } from "./test/socket-mock";

vi.mock("./lib/leave", () => ({ leaveFor: vi.fn() }));

const anonymous = () => ({ state: "anonymous" }) as const;

const missing = /does not exist, or you may not see it/;
/** What `/connect` asks for when it opens: a connection that waits for a yes. */
const waiting: PendingConnection = {
  replaces_unused: false,
  id: testId("ConnectionId", 1),
  kind: "sign_in",
  provider: "authentik",
  provider_email: null,
  account_email: "ana@example.org",
};

describe("where a path leads", () => {
  it.each([
    ["/setup", "Zettel is already set up"],
    ["/login", "Sign in"],
    ["/reset", "This reset link is not complete"],
    ["/invite", "This invite link is not complete"],
    ["/connect", "Connect your account"],
  ])("%s is open to anyone", async (path, title) => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "GET /api/auth/connect": () => waiting,
    });
    const { router } = renderApp(path);
    expect(await screen.findByRole("heading", { level: 1, name: title })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(path);
  });

  it.each([
    ["/w/family/settings/general", "General"],
    ["/w/family/settings/members", "Members"],
    ["/w/family/settings/groups", "Groups"],
    ["/w/family/settings/invites", "Invites"],
    ["/w/family/settings/links", "Public links"],
    ["/w/family/settings/tokens", "API tokens"],
    ["/w/family/settings/audit", "Audit log"],
    ["/w/family/settings/search", "Search index"],
    ["/account/profile", "Profile"],
    ["/account/security", "Security"],
    ["/admin/users", "Users"],
    ["/admin/audit", "Server audit log"],
    ["/admin/sso", "Single sign-on"],
    ["/w/family/settings/spaces", "Spaces"],
    ["/w/family/settings/orphans", "Pages without an owner"],
    ["/w/family/trash", "Trash"],
    ["/w/family/p/budget-0190000000007000800000000000000a", "Budget"],
  ])("%s is a screen of its own, in the shell", async (path, title) => {
    // The trash listens to the workspace for what changes in it.
    mockSockets();
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () =>
        signedIn({ instance_role: "admin", workspaces: [aWorkspace({ role: "owner" })] }),
      "GET /api/admin/sso/rules": () => listOf([]),
      "GET /api/admin/sso": () => ({ password: "everyone", providers: [], unlinked: [] }),
      ...emptySettings,
      ...emptySharing,
      "GET /api/workspaces/{workspace_id}/pages/{page_id}": () => aPage({ title: "Budget" }),
      "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit": () => null,
      "GET /api/workspaces/{workspace_id}/favorites": () => listOf([]),
      "GET /api/workspaces/{workspace_id}/recent": () => listOf([]),
    });
    renderApp(path);
    const heading = await screen.findByRole("heading", { level: 1, name: title });
    // Looked up now: the screen that says "Loading" has a main part of its own.
    expect(screen.getByRole("main")).toContainElement(heading);
  });

  it.each([
    ["/w/family/settings", "/w/family/settings/general"],
    ["/admin", "/admin/users"],
    ["/no-workspace", "/w/family"],
  ])("%s leads on to %s", async (path, destination) => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn({ instance_role: "admin" }),
      ...emptySettings,
    });
    const { router } = renderApp(path);
    await waitFor(() => expect(router.state.location.pathname).toBe(destination));
  });

  it("/ leads to a workspace, or to the page for someone who has none", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
    });
    const first = renderApp("/");
    await waitFor(() => expect(first.router.state.location.pathname).toBe("/w/family"));
    first.unmount();

    api.mock({ "GET /api/session": () => signedIn({ workspaces: [] }) });
    const second = renderApp("/");
    expect(await screen.findByText("You are in no workspace yet")).toBeInTheDocument();
    expect(second.router.state.location.pathname).toBe("/no-workspace");
  });

  it("/ leads to the workspace that was used last", async () => {
    const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace(), work] }),
    });
    const first = renderApp("/w/work");
    expect(await screen.findByRole("heading", { name: "Work" })).toBeInTheDocument();
    first.unmount();

    const { router } = renderApp("/");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
  });

  it("sends everyone to /setup until the server is claimed", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => ({ state: "setup_required" }),
    });
    for (const path of ["/", "/login", "/w/family"]) {
      const { router, unmount } = renderApp(path);
      await waitFor(() => expect(router.state.location.pathname).toBe("/setup"));
      unmount();
    }
  });

  it("sends someone signed out to /login, and back to where they were going", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    const { router } = renderApp("/w/family/settings/members");
    expect(await screen.findByRole("heading", { name: "Sign in" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/login");
    expect(router.state.location.search).toEqual({ next: "/w/family/settings/members" });

    api.mock({ "GET /api/session": () => signedIn(), ...emptySettings });
    renderApp(router.state.location.href);
    expect(await screen.findByRole("heading", { name: "Members" })).toBeInTheDocument();
  });

  // A provider that is asked by itself would sign the person straight in again.
  it("keeps saying in every tab that somebody signed out, as on the way Back, until someone signs in", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/logout": () => null,
    });
    await signOut();
    // Another tab of the browser, or one opened later: it has nothing of this one but the disk.
    window.sessionStorage.clear();
    const { router, unmount } = renderApp("/w/family");
    await waitFor(() =>
      expect(router.state.location.search).toEqual({ next: "/w/family", signed_out: true }),
    );
    await completeSignIn(aPerson());
    unmount();
    const later = renderApp("/w/family");
    await waitFor(() => expect(later.router.state.location.search).toEqual({ next: "/w/family" }));
  });

  it("keeps what the sign-in page reads from its address, and drops the rest", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    const { router } = renderApp("/login?with=oidc&sso=cancelled&password&next=%2Fw%2Ffamily&x=1");
    await screen.findByRole("heading", { name: "Sign in" });
    expect(router.state.location.search).toEqual({
      with: "oidc",
      sso: "cancelled",
      password: true,
      next: "/w/family",
    });
  });

  it.each([
    ["/login?sso", "/login", { sso: "" }],
    ["/login?sso=cancelled&next=//evil.example", "/login", { sso: "cancelled" }],
    ["/account/security?sso=already_linked&x=1", "/account/security", { sso: "already_linked" }],
  ])(
    "%s keeps the reason a provider failed with, whatever else is dropped",
    async (at, path, search) => {
      const signedInOrNot = path === "/login" ? anonymous : () => signedIn();
      mockApi({
        "GET /api/session": signedInOrNot,
        "GET /api/auth/methods": passwordOnly,
        ...emptySettings,
      });
      const { router } = renderApp(at);
      await screen.findByRole("heading", { level: 1 });
      expect(router.state.location.pathname).toBe(path);
      expect(router.state.location.search).toEqual(search);
    },
  );

  it("does not follow a `next` to another site", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
    });
    const { router } = renderApp("/login?next=//evil.example");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
  });
});

describe("not found", () => {
  it.each(["/nope", "/w/work", "/w/work/settings/members", "/w/family/nope", "/admin/users"])(
    "%s shows the one screen that gives nothing away",
    async (path) => {
      mockApi({
        "GET /api/auth/methods": passwordOnly,
        "GET /api/session": () => signedIn(),
      });
      renderApp(path);
      expect(await screen.findByText(missing)).toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Not found" })).toBeInTheDocument();
    },
  );
});

describe("a workspace that was just made", () => {
  it("is found, although no screen was watching the session", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn({ workspaces: [] }),
    });
    const { router, queryClient } = renderApp("/no-workspace");
    await screen.findByText("You are in no workspace yet");

    api.mock({ "GET /api/session": () => signedIn() });
    await act(async () => {
      await queryClient.invalidateQueries({ queryKey: keys.session });
      await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    });

    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
  });
});

describe("moving to another screen", () => {
  it("names it in the title and moves focus to its heading, but not on arrival", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
    });
    const { router } = renderApp("/w/family");
    await screen.findByRole("heading", { name: "Family" });
    await waitFor(() => expect(document.title).toBe("Family · Zettel"));
    expect(document.body).toHaveFocus();

    await act(() => router.navigate({ to: "/account/profile" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Profile" })).toHaveFocus());
    expect(document.title).toBe("Profile · Zettel");

    await act(() => router.navigate({ to: "/w/$slug", params: { slug: "nope" } }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Not found" })).toHaveFocus());
    expect(document.title).toBe("Not found · Zettel");
  });
});

describe("a workspace the person is removed from", () => {
  it("becomes 'not found' under an open screen", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
    });
    const { queryClient } = renderApp("/w/family");
    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();

    api.mock({ "GET /api/session": () => signedIn({ workspaces: [] }) });
    await act(() => queryClient.invalidateQueries({ queryKey: keys.session }));

    await waitFor(() => expect(screen.getByRole("heading")).toHaveTextContent("Not found"));
  });
});

describe("when something fails", () => {
  it("says that the server cannot be reached, and tries again", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => apiFailure("unavailable"),
    });
    renderApp("/w/family");
    expect(await screen.findByRole("heading", { name: "Something went wrong" })).toBeVisible();
    // Nothing is known of the person, so there is no shell. The screen has its landmark all the same.
    expect(screen.getByRole("main")).toContainElement(screen.getByRole("heading", { level: 1 }));
    // Said once, by the screen, and not in a toast as well.
    expect(screen.getAllByText("Something went wrong on the server. Try again.")).toHaveLength(1);

    api.mock({ "GET /api/session": () => signedIn() });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
  });

  it("asks to sign in again above the page, which stays", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      ...emptySettings,
    });
    renderApp("/w/family/settings/members");
    await screen.findByRole("heading", { name: "Members" });

    act(() => signInPrompt.open());

    expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Members", hidden: true })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText("Password")).toHaveFocus());

    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});
