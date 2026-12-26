import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";

import { InviteSignIn } from "./invite-sign-in";
import { leaveForProvider } from "./leave";
import { authorize, inviteToken, methods, renderAt } from "./testing";

vi.mock("./leave");

const METHODS = "GET /api/auth/methods";
const START = "POST /api/auth/sso/{provider}/start";

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
});

const form = (
  <form aria-label="New account">
    <button type="submit">Create account and join</button>
  </form>
);
const invite = <InviteSignIn token={inviteToken} passwordForm={form} />;
const accountForm = () => screen.queryByRole("form", { name: "New account" });
const joinButton = () => screen.findByRole("button", { name: "Join with authentik" });

describe("an invite, opened by somebody who is not signed in", () => {
  it("offers the form for a new account alone on a server without a provider", async () => {
    mockApi({ [METHODS]: () => methods({ providers: [] }) });
    renderAt("/invite", invite);

    expect(await screen.findByRole("form", { name: "New account" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Join with/ })).not.toBeInTheDocument();
    expect(screen.queryByText("or")).not.toBeInTheDocument();
  });

  it("offers the provider above the form", async () => {
    mockApi({ [METHODS]: () => methods() });
    renderAt("/invite", invite);

    const button = await joinButton();
    const password = screen.getByRole("form", { name: "New account" });
    expect(button.compareDocumentPosition(password)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(screen.getByText("or")).toBeInTheDocument();
  });

  it("offers only the provider where passwords are for admins, and says why", async () => {
    mockApi({ [METHODS]: () => methods({ password: "admins" }) });
    renderAt("/invite", invite);

    await joinButton();
    expect(accountForm()).not.toBeInTheDocument();
    expect(screen.queryByText("or")).not.toBeInTheDocument();
    expect(screen.getByText(/People sign in to this server through authentik/)).toBeInTheDocument();
  });

  it("sends the invite's token in the body of the request, and puts it into no address", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    const { router } = renderAt("/invite", invite);

    await user.click(await joinButton());

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toEqual([
      { path: { provider: "oidc" }, query: {}, body: { purpose: "invite", token: inviteToken } },
    ]);
    // Neither the page's own address, nor the one it leaves for, which is the server's.
    expect(router.state.location.href).toBe("/invite");
    expect(window.location.href).not.toContain(inviteToken);
    expect(vi.mocked(leaveForProvider).mock.calls[0]?.[0].href).toBe(authorize);
    expect(document.body.innerHTML).not.toContain(inviteToken);
  });

  it("says that the invite is over, when it is", async () => {
    const user = userEvent.setup();
    mockApi({ [METHODS]: () => methods(), [START]: () => apiFailure("link_invalid") });
    renderAt("/invite", invite);

    await user.click(await joinButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This invite no longer works: it was used, revoked or has expired. Ask for a new one.",
    );
    expect(leaveForProvider).not.toHaveBeenCalled();
  });

  it("still offers the form when the server cannot say what else there is", async () => {
    mockApi({ [METHODS]: () => apiFailure("unavailable") });
    renderAt("/invite", invite);

    expect(await screen.findByRole("form", { name: "New account" })).toBeInTheDocument();
  });
});
