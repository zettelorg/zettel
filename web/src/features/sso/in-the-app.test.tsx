import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { desktopApp, type ZettelDesktop } from "@/lib/desktop";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";

import { goOnInBrowser, leaveForProvider, stopInBrowser } from "./leave";
import { SignedOutNotice } from "./signed-out-notice";
import { SignInMethodsPanel } from "./sign-in-methods-panel";
import { METHODS, options, passwordForm, providerButton, START } from "./sign-in-options.fixtures";
import { accountSignIn, authorize, methods, notLinked, renderAt, signInMethod } from "./testing";

vi.mock("./leave");
vi.mock("@/lib/desktop");

const LIST = "GET /api/me/sign-in";

const app: ZettelDesktop = {
  version: "0.3.0",
  notify: () => undefined,
  setUnread: () => undefined,
  openExternal: () => undefined,
};

beforeEach(() => {
  vi.mocked(desktopApp).mockReturnValue(app);
  for (const left of [goOnInBrowser, leaveForProvider, stopInBrowser]) vi.mocked(left).mockReset();
});

function open(node = options(), handlers: MockHandlers = {}, address = "/login") {
  const api = mockApi({
    [METHODS]: () => methods(),
    [START]: () => ({ url: authorize }),
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderAt(address, node) };
}

const waiting = () => screen.findByRole("group", { name: "Go on in your browser" });
const button = (name: string) => screen.getByRole("button", { name });

describe("signing in in the desktop app", () => {
  it.each([
    ["any", "sign_in"],
    ["fresh", "again"],
  ] as const)(
    "goes on in the browser with proof: %s, and asks the server nothing",
    async (proof, purpose) => {
      const { api, user } = open(options({ proof, returnTo: "/w/family" }));
      await user.click(await providerButton());

      expect(await waiting()).toHaveFocus();
      expect(goOnInBrowser).toHaveBeenCalledExactlyOnceWith({
        provider: "oidc",
        purpose,
        next: "/w/family",
      });
      expect(screen.getByRole("status")).toHaveTextContent("Go on in your browser");
      expect(passwordForm()).not.toBeInTheDocument();
      expect(api.calls(START)).toEqual([]);
      expect(leaveForProvider).not.toHaveBeenCalled();
    },
  );

  it("opens the browser once more for whoever closed it", async () => {
    const { user } = open();
    await user.click(await providerButton());
    await waiting();
    await user.click(button("Open the browser again"));

    expect(goOnInBrowser).toHaveBeenCalledTimes(2);
    const [first, second] = vi.mocked(goOnInBrowser).mock.calls;
    expect(second).toEqual(first);
    expect(await waiting()).toBeInTheDocument();
  });

  it("goes back to the ways to sign in after a cancel, and says what happened", async () => {
    const { user } = open(options(), {}, "/login?sso=expired");
    await user.click(await providerButton());
    await waiting();
    await user.click(button("Cancel"));

    expect(stopInBrowser).toHaveBeenCalledOnce();
    expect(await screen.findByRole("alert")).toHaveTextContent(/so nothing changed/);
    expect(passwordForm()).toBeInTheDocument();
    // And it can begin again.
    await user.click(await providerButton());
    expect(await waiting()).toBeInTheDocument();
    expect(goOnInBrowser).toHaveBeenCalledTimes(2);
  });

  it("never begins without a press, whatever the server is set up for", async () => {
    open(options(), { [METHODS]: () => methods({ redirect_to: "oidc" }) });
    expect(await providerButton()).toBeEnabled();
    expect(goOnInBrowser).not.toHaveBeenCalled();
    expect(leaveForProvider).not.toHaveBeenCalled();
  });

  it("does not say above a page that the page is left", async () => {
    open(options({ place: "dialog" }));
    await providerButton();
    expect(screen.getByText(/this page is loaded again/)).toBeInTheDocument();
    expect(screen.queryByText(/leaves this page/)).not.toBeInTheDocument();
  });
});

describe("signing out in the desktop app", () => {
  it("says that it is the browser of the computer that may still be signed in", async () => {
    open(<SignedOutNotice />);
    expect(
      await screen.findByText(/The browser of this computer may still be signed in to authentik/),
    ).toBeInTheDocument();
  });
});

describe("connecting an account in the desktop app", () => {
  const panel = (start: MockHandlers = {}) =>
    open(
      <SignInMethodsPanel />,
      { [LIST]: () => accountSignIn(notLinked), ...start },
      "/account/security",
    );

  it("goes on in the browser once the server has said that it may", async () => {
    const { api, user } = panel();
    await user.click(within(await signInMethod("authentik")).getByRole("button"));

    await waiting();
    expect(api.calls(START).map(({ body }) => body)).toEqual([{ purpose: "link" }]);
    expect(goOnInBrowser).toHaveBeenCalledExactlyOnceWith({
      provider: "oidc",
      purpose: "link",
      next: "/account/security",
    });
    expect(leaveForProvider).not.toHaveBeenCalled();

    await user.click(button("Cancel"));
    expect(await screen.findByRole("alert")).toHaveTextContent(/so nothing changed/);
    expect(within(await signInMethod("authentik")).getByRole("button")).toBeEnabled();
  });

  it("sends nobody off who has to prove first who they are", async () => {
    const { user } = panel({ [START]: () => apiFailure("reauthenticate") });
    await user.click(within(await signInMethod("authentik")).getByRole("button"));

    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(/Connect/));
    expect(goOnInBrowser).not.toHaveBeenCalled();
  });
});
