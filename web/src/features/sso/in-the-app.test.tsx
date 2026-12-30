import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { desktopApp, type ZettelDesktop } from "@/lib/desktop";
import { clearSignedOut, markSignedOut } from "@/lib/signed-out";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { settle } from "@/test/rest";

import { goOnInBrowser, leaveForProvider, stopInBrowser } from "./leave";
import { LastUserWarning, SignedOutNotice } from "./signed-out-notice";
import { SignInMethodsPanel } from "./sign-in-methods-panel";
import { METHODS, options, passwordForm, providerButton, START } from "./sign-in-options.fixtures";
import {
  accountSignIn,
  aProvider,
  authorize,
  methods,
  notLinked,
  renderAt,
  signInMethod,
} from "./testing";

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
  clearSignedOut();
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

    expect(await screen.findByRole("alert")).toHaveTextContent(/so nothing changed/);
    await waitFor(() => expect(stopInBrowser).toHaveBeenCalledOnce());
    expect(passwordForm()).toBeInTheDocument();
    // The button that was pressed is gone, and the keyboard is not lost with it.
    expect(screen.getByRole("group", { name: "Ways to sign in" })).toHaveFocus();
    // And it can begin again.
    await user.click(await providerButton());
    expect(await waiting()).toBeInTheDocument();
    expect(goOnInBrowser).toHaveBeenCalledTimes(2);
  });

  it("ends with its screen, however that goes, and not when the screen is only drawn twice", async () => {
    const { user, unmount } = open(<StrictMode>{options({ place: "dialog" })}</StrictMode>);
    await user.click(await providerButton());
    await waiting();
    await settle();
    expect(stopInBrowser).not.toHaveBeenCalled();

    // As when the dialog is closed, or another screen of the app is shown.
    unmount();
    await waitFor(() => expect(stopInBrowser).toHaveBeenCalledOnce());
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

describe("the last person of a shared computer", () => {
  const warning = (verb: "Continue" | "Join") => {
    markSignedOut();
    open(<LastUserWarning providers={[aProvider()]} verb={verb} />);
  };

  it("is named for the browser of the computer, where signing in goes on", async () => {
    warning("Continue");
    expect(await screen.findByText(/the browser of this computer may still/)).toBeInTheDocument();
  });

  it("is no matter for joining, which stays in the app and its own cookies", async () => {
    warning("Join");
    await settle();
    expect(screen.queryByText(/Somebody signed out of Zettel/)).not.toBeInTheDocument();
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
    await waitFor(() => expect(stopInBrowser).toHaveBeenCalledOnce());
    const connect = within(await signInMethod("authentik")).getByRole("button");
    expect(connect).toBeEnabled();
    expect(connect).toHaveFocus();
  });

  it("says nothing of an earlier cancel beside why a new try failed", async () => {
    const { api, user } = panel();
    const connect = async () => within(await signInMethod("authentik")).getByRole("button");
    await user.click(await connect());
    await waiting();
    await user.click(button("Cancel"));
    await screen.findByRole("alert");

    const answer = deferred();
    api.mock({
      [START]: async () => {
        await answer.promise;
        return apiFailure("unavailable");
      },
    });
    await user.click(await connect());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    answer.resolve();
    expect(await screen.findByRole("alert")).toHaveTextContent(/does not answer/);
    expect(screen.queryByText(/so nothing changed/)).not.toBeInTheDocument();
  });

  it("does not begin after its screen has gone, whatever the server says then", async () => {
    const answer = deferred();
    const { api, user, unmount } = panel({
      [START]: async () => {
        await answer.promise;
        return { url: authorize };
      },
    });
    await user.click(within(await signInMethod("authentik")).getByRole("button"));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    unmount();
    answer.resolve();
    await settle();
    expect(goOnInBrowser).not.toHaveBeenCalled();
  });

  it("sends nobody off who has to prove first who they are", async () => {
    const { user } = panel({ [START]: () => apiFailure("reauthenticate") });
    await user.click(within(await signInMethod("authentik")).getByRole("button"));

    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(/Connect/));
    expect(goOnInBrowser).not.toHaveBeenCalled();
  });
});
