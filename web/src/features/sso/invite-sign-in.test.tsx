import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { markSignedOut } from "@/lib/signed-out";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { InviteSignIn } from "./invite-sign-in";
import { leaveForProvider } from "./leave";
import { aProvider, authorize, inviteToken, methods, renderAt } from "./testing";

vi.mock("./leave");

const METHODS = "GET /api/auth/methods";
const START = "POST /api/auth/sso/{provider}/start";

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
});

const form = (
  <form aria-label="New account">
    <input aria-label="Your name" />
    <button type="submit">Create account and join</button>
  </form>
);
const typed = () => screen.getByRole("textbox", { name: "Your name" });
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
    expect(screen.getByText(/People sign in to this server through authentik/)).toHaveTextContent(
      /This server does not accept a new account with a password\./,
    );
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

  it("warns, after somebody signed out in this browser, as whom the button would join", async () => {
    // Bob signed out of Zettel here. Cy opens her invite on the same computer.
    markSignedOut();
    mockApi({ [METHODS]: () => methods() });
    renderAt("/invite", invite);

    const warning = await screen.findByRole("note");
    expect(warning).toHaveTextContent(
      "Somebody signed out of Zettel in this browser, and it may still be signed in to authentik. “Join with authentik” would then join as whoever used authentik here last, and use up this invite. If that was not you, sign out of authentik first.",
    );
    expect(screen.getByRole("link", { name: "sign out of authentik" })).toHaveAttribute(
      "href",
      "https://sso.example.org/application/o/zettel/end-session/",
    );
    // The warning comes before the button it is about.
    expect(warning.compareDocumentPosition(await joinButton())).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
  });

  it("says where to sign out when the provider has no page for it that a browser may be sent to", async () => {
    markSignedOut();
    mockApi({ [METHODS]: () => methods({ providers: [aProvider({ sign_out_url: null })] }) });
    renderAt("/invite", invite);

    expect(await screen.findByRole("note")).toHaveTextContent(
      /If that was not you, sign out on authentik’s own page first\./,
    );
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("warns of nothing in a browser nobody signed out of", async () => {
    mockApi({ [METHODS]: () => methods() });
    renderAt("/invite", invite);

    await joinButton();
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });

  it("still offers the form when the server cannot say what else there is", async () => {
    mockApi({ [METHODS]: () => apiFailure("unavailable") });
    renderAt("/invite", invite);

    expect(await screen.findByRole("form", { name: "New account" })).toBeInTheDocument();
  });

  it("offers the form after three seconds without an answer, and keeps what was typed when it comes", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const answer = deferred();
    mockApi({
      [METHODS]: async () => {
        await answer.promise;
        return methods({ password: "admins" });
      },
    });
    const { container } = renderAt("/invite", invite);
    await waitFor(() => expect(container.querySelector("[aria-busy]")).not.toBeNull());
    expect(accountForm()).not.toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(3100);
    expect(await screen.findByRole("form", { name: "New account" })).toBeInTheDocument();
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    await user.type(typed(), "Cy");

    answer.resolve();
    expect(await joinButton()).toBeEnabled();
    vi.useRealTimers();
    // The form came first, so it stays, also where the server would not have offered it. The
    // page says what the server will do with it, and offers no choice between the two.
    expect(typed()).toHaveValue("Cy");
    expect(accountForm()).toBeVisible();
    expect(screen.getByText(/People sign in to this server through authentik/)).toHaveTextContent(
      /This server does not accept a new account with a password\./,
    );
    expect(screen.queryByText("or")).not.toBeInTheDocument();
  });

  it("keeps the button and what was typed when asking the server again fails", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => methods() });
    const { queryClient } = renderAt("/invite", invite);
    await joinButton();
    await user.type(typed(), "Cy");

    api.mock({ [METHODS]: () => apiFailure("unavailable") });
    await queryClient.invalidateQueries({ queryKey: keys.signInMethods });
    await waitFor(() => expect(api.calls(METHODS)).toHaveLength(2));

    expect(await joinButton()).toBeEnabled();
    expect(typed()).toHaveValue("Cy");
  });

  it("keeps what was typed when the server answers after having failed", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => apiFailure("internal") });
    renderAt("/invite", invite);
    await user.type(await screen.findByRole("textbox", { name: "Your name" }), "Cy");

    api.mock({ [METHODS]: () => methods() });
    await user.click(screen.getByRole("button", { name: "Ask again" }));

    expect(await joinButton()).toBeEnabled();
    expect(typed()).toHaveValue("Cy");
  });
});
