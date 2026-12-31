import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { listOf } from "@/test/lists";
import { renderApp } from "@/test/render-app";

import type * as Pages from "./pages";
import { preloadPage } from "./pages";
import { anaAs } from "./test-data";

vi.mock("./pages", async (original) => ({
  ...(await original<typeof Pages>()),
  preloadPage: vi.fn(),
}));

const everyPage = [
  "General",
  "Members",
  "Groups",
  "Invites",
  "Public links",
  "API tokens",
  "Audit log",
  "Search index",
  "Spaces",
  "Assistant",
  "Pages without an owner",
  "Import",
];

describe("the pages of a workspace's settings", () => {
  it.each<[WorkspaceRole, string[]]>([
    ["guest", ["General", "API tokens", "Spaces"]],
    // Whoever may add pages may bring notes in. A guest may not.
    ["member", ["General", "Members", "Groups", "API tokens", "Spaces", "Assistant", "Import"]],
    ["admin", everyPage],
    ["owner", everyPage],
  ])("offer a %s what they may open", async (role, pages) => {
    mockApi({ "GET /api/session": () => anaAs(role) });
    renderApp("/w/family/settings/general");
    const nav = await screen.findByRole("navigation", { name: "Family settings" });
    const links = within(nav).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(pages);
  });

  it("mark the page that is open", async () => {
    mockApi({ "GET /api/session": () => anaAs("member") });
    renderApp("/w/family/settings/general");
    const nav = await screen.findByRole("navigation", { name: "Family settings" });
    expect(within(nav).getByRole("link", { name: "General" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(within(nav).getByRole("link", { name: "Members" })).not.toHaveAttribute("aria-current");
  });

  // On a narrow screen the row of pages is wider than the window.
  it("bring the open page's link into view", async () => {
    const scrolled: Element[] = [];
    // The document of the tests cannot scroll an element, so it is given a way to.
    Object.defineProperty(Element.prototype, "scrollIntoView", {
      configurable: true,
      value(this: Element) {
        scrolled.push(this);
      },
    });
    try {
      mockApi({
        "GET /api/session": () => anaAs("guest"),
        "GET /api/workspaces/{workspace_id}/tokens": () => listOf([]),
      });
      renderApp("/w/family/settings/tokens");
      const nav = await screen.findByRole("navigation", { name: "Family settings" });
      const current = within(nav).getByRole("link", { name: "API tokens" });
      await waitFor(() => expect(scrolled).toContain(current));
    } finally {
      Reflect.deleteProperty(Element.prototype, "scrollIntoView");
    }
  });

  it("load a page's code when its link is pointed at or focused, before it is followed", async () => {
    const user = userEvent.setup();
    mockApi({ "GET /api/session": () => anaAs("member") });
    renderApp("/w/family/settings/general");
    const nav = await screen.findByRole("navigation", { name: "Family settings" });
    expect(preloadPage).not.toHaveBeenCalled();

    await user.hover(within(nav).getByRole("link", { name: "Members" }));
    expect(preloadPage).toHaveBeenLastCalledWith("members");

    // By keyboard: from the link before it, whatever the shell puts before the row.
    within(nav).getByRole("link", { name: "Members" }).focus();
    await user.tab();
    expect(within(nav).getByRole("link", { name: "Groups" })).toHaveFocus();
    expect(preloadPage).toHaveBeenLastCalledWith("groups");
  });

  it("find out that the role has changed when the server refuses, and then say who may", async () => {
    const user = userEvent.setup();
    // Ana was an admin when the page was loaded. Somebody has made her a member since.
    let role: WorkspaceRole = "admin";
    mockApi({
      "GET /api/session": () => anaAs(role),
      "GET /api/workspaces/{workspace_id}/invites": () => apiFailure("forbidden"),
    });
    renderApp("/w/family/settings/invites");
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load the invites.");

    role = "member";
    await user.click(screen.getByRole("button", { name: "Try again" }));

    expect(await screen.findByRole("note")).toHaveTextContent(/Only admins and owners of Family/);
    const nav = screen.getByRole("navigation", { name: "Family settings" });
    expect(within(nav).queryByRole("link", { name: "Invites" })).not.toBeInTheDocument();
  });

  // No handler for the lists: asking for one would fail the test.
  it.each([
    ["member", "/w/family/settings/invites", "Invites", /Only admins and owners of Family/],
    ["member", "/w/family/settings/audit", "Audit log", /Only admins and owners of Family/],
    ["member", "/w/family/settings/search", "Search index", /Only admins and owners of Family/],
    ["guest", "/w/family/settings/members", "Members", /Guests of Family cannot see/],
    ["guest", "/w/family/settings/groups", "Groups", /Guests of Family cannot see/],
  ] as const)(
    "tell a %s at %s who may open it, without asking the server",
    async (role, path, title, sentence) => {
      mockApi({ "GET /api/session": () => anaAs(role) });
      renderApp(path);
      expect(await screen.findByRole("heading", { name: title, level: 1 })).toBeInTheDocument();
      expect(screen.getByRole("note")).toHaveTextContent(sentence);
    },
  );
});
