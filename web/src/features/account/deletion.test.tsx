import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { AccountDeletion, LeftWorkspace } from "@/api/types";
import type * as Session from "@/app/session";
import { mayDeleteAccount } from "@/app/session";
import { holdWork, loadEditor, unsavedWork } from "@/editor";
import { leaveFor } from "@/lib/leave";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testSlug } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { whenTestEnds } from "@/test/rest";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

vi.mock("@/app/session", async (original) => {
  const real = await original<typeof Session>();
  return { ...real, mayDeleteAccount: vi.fn(real.mayDeleteAccount) };
});

const DELETE = "DELETE /api/me";

const family: LeftWorkspace = {
  id: testId("WorkspaceId", 1),
  name: "Family",
  slug: testSlug("family"),
  after: "stays",
};
const garden: LeftWorkspace = {
  id: testId("WorkspaceId", 2),
  name: "Garden",
  slug: testSlug("garden"),
  after: "goes",
};

function serve(workspaces: LeftWorkspace[], more: MockHandlers = {}) {
  const deletion: AccountDeletion = { workspaces };
  return mockApi({
    "GET /api/session": () =>
      signedIn({
        workspaces: workspaces.map(({ id, name, slug }) => aWorkspace({ id, name, slug })),
      }),
    "GET /api/me/deletion": () => deletion,
    ...more,
  });
}

async function ask(user: UserEvent) {
  await user.click(await screen.findByRole("button", { name: "Delete account…" }));
  return screen.findByRole("dialog", { name: "Delete your account?" });
}

const press = (dialog: HTMLElement) =>
  within(dialog).getByRole("button", { name: "Delete my account" });

describe("deleting one's own account", () => {
  it("says what becomes of each workspace, and offers an export of it first", async () => {
    const user = userEvent.setup();
    serve([family, garden]);
    renderApp("/account/profile");
    const dialog = await ask(user);
    const all = await within(dialog).findByRole("list", { name: "Your workspaces" });
    const [first, second] = within(all).getAllByRole("listitem");
    expect(first).toHaveTextContent("Your pages in shared spaces stay.");
    expect(second).toHaveTextContent("Nobody else is in it, so it goes with you");
    const links = within(within(dialog).getByRole("group", { name: "Export Garden" }));
    expect(links.getByRole("link", { name: "As Markdown" })).toHaveAttribute(
      "href",
      `/api/workspaces/${garden.id}/export?format=markdown`,
    );
  });

  it("is not possible while a workspace needs another owner, and leads to its members", async () => {
    const user = userEvent.setup();
    serve([{ ...family, after: "needs_owner" }]);
    renderApp("/account/profile");
    const dialog = await ask(user);
    const link = await within(dialog).findByRole("link", { name: "Members of Family" });
    expect(link).toHaveAttribute("href", "/w/family/settings/members");
    expect(press(dialog)).toBeDisabled();
  });

  it("clears this browser once the account is gone", async () => {
    const user = userEvent.setup();
    const api = serve([family], { [DELETE]: () => null, "POST /api/auth/logout": () => null });
    renderApp("/account/profile");
    const dialog = await ask(user);
    await waitFor(() => expect(press(dialog)).toBeEnabled());
    await user.click(press(dialog));
    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/login?signed_out"));
    expect(api.calls(DELETE)).toHaveLength(1);
  });

  it("asks about what is not saved before the server hears of it, and sends nothing if they stay", async () => {
    const user = userEvent.setup();
    const api = serve([family], { [DELETE]: () => null, "POST /api/auth/logout": () => null });
    renderApp("/account/profile");
    loadEditor();
    const words = "a comment that was not sent";
    act(() => holdWork("test", { page: testId("PageId", 1), text: words }));
    whenTestEnds(() => holdWork("test", null));
    await waitFor(() => expect(unsavedWork().pages).toBe(1));
    const dialog = await ask(user);
    await waitFor(() => expect(press(dialog)).toBeEnabled());
    await user.click(press(dialog));
    await user.click(await screen.findByRole("button", { name: "Keep my account" }));
    await waitFor(() => expect(screen.queryByText("This is not saved")).toBeNull());
    expect(api.calls(DELETE)).toHaveLength(0);

    // Also right after that.
    await user.click(press(dialog));
    await user.click(await screen.findByRole("button", { name: "Delete it now" }));
    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/login?signed_out"));
    expect(api.calls(DELETE)).toHaveLength(1);
  });

  it("says so when it cannot find out what is not saved, and the next press works", async () => {
    const user = userEvent.setup();
    const api = serve([family], { [DELETE]: () => null, "POST /api/auth/logout": () => null });
    vi.mocked(mayDeleteAccount).mockRejectedValueOnce(new TypeError("Failed to fetch"));
    renderApp("/account/profile");
    const dialog = await ask(user);
    await waitFor(() => expect(press(dialog)).toBeEnabled());
    await user.click(press(dialog));
    expect(await within(dialog).findByText(/^Your account was not deleted/)).toBeVisible();
    expect(api.calls(DELETE)).toHaveLength(0);
    await user.click(press(dialog));
    await waitFor(() => expect(api.calls(DELETE)).toHaveLength(1));
  });

  it("asks who it is when the last sign-in was long ago, and sends nothing by itself", async () => {
    const user = userEvent.setup();
    const api = serve([family], { [DELETE]: () => apiFailure("reauthenticate") });
    renderApp("/account/profile");
    const dialog = await ask(user);
    await waitFor(() => expect(press(dialog)).toBeEnabled());
    await user.click(press(dialog));
    expect(await screen.findByText(/^Sign in again first: this needs proof/)).toBeInTheDocument();
    expect(await screen.findByLabelText("Password")).toBeInTheDocument();
    expect(api.calls(DELETE)).toHaveLength(1);
  });

  it("says why the only admin of a server stays", async () => {
    const user = userEvent.setup();
    serve([family], { [DELETE]: () => apiFailure("last_admin") });
    renderApp("/account/profile");
    const dialog = await ask(user);
    await waitFor(() => expect(press(dialog)).toBeEnabled());
    await user.click(press(dialog));
    expect(await within(dialog).findByText(/You are the only admin of this server/)).toBeVisible();
  });
});
