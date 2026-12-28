import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { NewWorkspaces } from "@/api/types";
import { leaveFor } from "@/lib/leave";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId, testSlug } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const allowed: NewWorkspaces = { state: "allowed" };
const smiths = aWorkspace({
  id: testId("WorkspaceId", 7),
  name: "Smith Family",
  slug: testSlug("smith-family"),
  role: "owner",
});

async function open(right = allowed, name = "Ana") {
  const nowhere = () => signedIn({ workspaces: [], new_workspaces: right, display_name: name });
  const api = mockApi({ "GET /api/session": nowhere });
  const app = renderApp("/no-workspace");
  await screen.findByRole("heading", { level: 1, name: "You are in no workspace yet" });
  return { ...app, api, user: userEvent.setup() };
}

const nameField = () => screen.getByLabelText("Workspace name");
const createButton = () => screen.getByRole("button", { name: "Create workspace" });

describe("someone who is in no workspace", () => {
  it("makes one with a single press, named after them, and it opens", async () => {
    const { api, user, router } = await open();
    api.mock({ "POST /api/workspaces": () => smiths });
    expect(nameField()).toHaveValue("Ana's workspace");
    // Nothing is made by looking at the page.
    expect(api.calls("POST /api/workspaces")).toEqual([]);

    await user.click(createButton());
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
    expect(api.calls("POST /api/workspaces")).toEqual([
      { path: null, query: {}, body: { name: "Ana's workspace", slug: "ana-workspace" } },
    ]);
  });

  it("gives it the name they type, and asks for one", async () => {
    const { api, user } = await open();
    api.mock({ "POST /api/workspaces": () => apiFailure("internal") });
    await user.clear(nameField());
    await user.click(createButton());
    expect(nameField()).toHaveAccessibleDescription(/Give the workspace a name\./);
    expect(api.calls("POST /api/workspaces")).toEqual([]);

    await user.type(nameField(), " Smith Family ");
    await user.click(createButton());
    await waitFor(() => expect(api.calls("POST /api/workspaces")).toHaveLength(1));
    expect(api.calls("POST /api/workspaces")[0]?.body).toEqual({
      name: "Smith Family",
      slug: "smith-family",
    });
  });

  it("does not mind that another Ana was first", async () => {
    const { api, user, router } = await open();
    const answers = [() => apiFailure("slug_taken"), () => smiths];
    api.mock({ "POST /api/workspaces": () => answers.shift()?.() ?? apiFailure("internal") });
    await user.click(createButton());
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
    const [, second] = api.calls("POST /api/workspaces");
    expect(JSON.stringify(second?.body)).toMatch(
      /^{"name":"Ana's workspace","slug":"ana-workspace-[0-9a-f]{6}"}$/,
    );
  });

  it("has a name for somebody whose own is as long as a name can be", async () => {
    await open(allowed, "N".repeat(100));
    expect(nameField()).toHaveValue("My workspace");
  });

  it("is told of invites too, for whoever was meant to join one", async () => {
    await open();
    expect(screen.getByRole("main")).toContainElement(screen.getByRole("heading", { level: 1 }));
    expect(screen.getByText(/ask somebody in it for an invite link/)).toBeInTheDocument();
    expect(screen.getByText(/ana@example\.org/)).toBeInTheDocument();
  });

  it.each([
    [{ state: "only_admins" }, /only its admins make workspaces\. Ask one of them.*invite link/],
    [{ state: "not_let_in" }, /have not let you in as more than a guest\. Ask one of them/],
    [{ state: "limit_reached", limit: 3 }, /as many workspaces as one person can have/],
  ] as const)("is offered none where the server makes none for them: %j", async (right, words) => {
    await open(right);
    expect(screen.getByText(words)).toBeInTheDocument();
    expect(screen.getByText(/invite link, and open it in this browser/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Create workspace" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Workspace name")).not.toBeInTheDocument();
  });

  it("learns that only admins make workspaces by now, and the page says so from then on", async () => {
    const { api, user } = await open();
    api.mock({
      "POST /api/workspaces": () => apiFailure("workspaces_by_admins"),
      "GET /api/session": () =>
        signedIn({ workspaces: [], new_workspaces: { state: "only_admins" } }),
    });
    await user.click(createButton());
    expect(await screen.findByText(/only its admins make workspaces/)).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Create workspace" })).not.toBeInTheDocument(),
    );
  });

  it("finds the workspace whose answer got lost, and makes no second one", async () => {
    const { api, user } = await open();
    api.mock({
      "POST /api/workspaces": () => apiFailure("outcome_unknown"),
      "GET /api/session": () => signedIn({ workspaces: [smiths] }),
    });
    await user.click(createButton());
    expect(
      await screen.findByRole("heading", { level: 1, name: "You are in Smith Family" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Smith Family" })).toHaveAttribute(
      "href",
      "/w/smith-family",
    );
    expect(api.calls("POST /api/workspaces")).toHaveLength(1);
  });

  it("cannot make two by pressing twice", async () => {
    const answer = deferred();
    const { api, user, router } = await open();
    api.mock({
      "POST /api/workspaces": async () => {
        await answer.promise;
        return smiths;
      },
    });
    await user.click(createButton());
    await waitFor(() => expect(createButton()).toHaveAttribute("aria-busy", "true"));
    await user.click(createButton());
    expect(api.calls("POST /api/workspaces")).toHaveLength(1);
    answer.resolve();
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/smith-family"));
  });

  it("can sign out, which says so only once the server agreed", async () => {
    const { api, user } = await open();
    api.mock({ "POST /api/auth/logout": () => null });
    await user.click(screen.getByRole("button", { name: "Sign out" }));
    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/login?signed_out"));
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
  });
});
