import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { markSignedOut } from "@/lib/signed-out";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { leaveForProvider, stopLeaving } from "./leave";
import { SignInOptions, type SignInOptionsProps } from "./sign-in-options";
import { authorize, methods, renderAt } from "./testing";

vi.mock("./leave");

const METHODS = "GET /api/auth/methods";
const START = "POST /api/auth/sso/{provider}/start";

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
  vi.mocked(stopLeaving).mockReset();
});

const form = (
  <form aria-label="Password sign-in">
    <button type="submit">Sign in</button>
  </form>
);

function options(changes: Partial<SignInOptionsProps> = {}) {
  return <SignInOptions place="page" proof="any" returnTo="/" passwordForm={form} {...changes} />;
}

const passwordForm = () => screen.queryByRole("form", { name: "Password sign-in" });
const providerButton = () => screen.findByRole("button", { name: "Continue with authentik" });

describe("the ways to sign in", () => {
  it("are the password form alone on a server without a provider", async () => {
    mockApi({ [METHODS]: () => methods({ providers: [] }) });
    renderAt("/login", options());

    expect(await screen.findByRole("form", { name: "Password sign-in" })).toBeInTheDocument();
    expect(screen.queryByText("or")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Continue with/ })).not.toBeInTheDocument();
  });

  it("put the provider first, then the password form after an “or”", async () => {
    mockApi({ [METHODS]: () => methods() });
    renderAt("/login", options());

    const button = await providerButton();
    const or = screen.getByText("or");
    const password = screen.getByRole("form", { name: "Password sign-in" });
    expect(button.compareDocumentPosition(or)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(or.compareDocumentPosition(password)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it("fold the password form away where only admins may use it, and say whom it is for", async () => {
    const user = userEvent.setup();
    mockApi({ [METHODS]: () => methods({ password: "admins" }) });
    renderAt("/login", options());

    await providerButton();
    expect(passwordForm()).not.toBeInTheDocument();
    expect(screen.queryByText("or")).not.toBeInTheDocument();

    const fold = screen.getByRole("button", { name: "Sign in with a password" });
    expect(fold).toHaveAttribute("aria-expanded", "false");
    await user.click(fold);

    expect(fold).toHaveAttribute("aria-expanded", "true");
    expect(passwordForm()).toBeInTheDocument();
    expect(
      screen.getByText(/Only admins of this server sign in with a password/),
    ).toBeInTheDocument();
  });

  it("open the folded form at /login?password, the address for a day without the provider", async () => {
    mockApi({ [METHODS]: () => methods({ password: "admins", redirect_to: "oidc" }) });
    renderAt("/login?password", options());

    expect(await screen.findByRole("form", { name: "Password sign-in" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Sign in with a password" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
  });

  it("still show the password form when the server cannot say what else there is", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => apiFailure("internal") });
    renderAt("/login", options());

    expect(await screen.findByRole("form", { name: "Password sign-in" })).toBeInTheDocument();
    expect(
      screen.getByText(/could not say whether there are other ways to sign in/),
    ).toBeInTheDocument();

    api.mock({ [METHODS]: () => methods() });
    await user.click(screen.getByRole("button", { name: "Ask again" }));
    expect(await providerButton()).toBeInTheDocument();
  });
});

describe("the provider's button", () => {
  it("asks for a sign-in that leads back to where the person was going", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    renderAt("/login", options({ returnTo: "/w/family/settings/members" }));

    await user.click(await providerButton());

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toEqual([
      {
        path: { provider: "oidc" },
        query: {},
        body: { purpose: "sign_in", return_to: "/w/family/settings/members" },
      },
    ]);
    // A click: Back leads to this page again.
    expect(vi.mocked(leaveForProvider).mock.calls[0]?.[1]).toBe("assign");
  });

  it("asks the provider for fresh proof when the app wants to know that it is really them", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    renderAt(
      "/account/security",
      options({ place: "dialog", proof: "fresh", returnTo: "/account/security" }),
    );

    await user.click(await providerButton());

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)[0]?.body).toEqual({ purpose: "again", return_to: "/account/security" });
  });

  it("never passes on a place the server would refuse to send somebody back to", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    renderAt("/login", options({ returnTo: "//evil.test/w/" }));

    await user.click(await providerButton());

    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toEqual({ purpose: "sign_in", return_to: "/" });
  });

  it("is busy while the server is asked, and takes no second click", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const api = mockApi({
      [METHODS]: () => methods(),
      [START]: async () => {
        await answer.promise;
        return { url: authorize };
      },
    });
    renderAt("/login", options());

    const button = await providerButton();
    await user.click(button);
    // Busy, and still in the tab order: focus stays where the person left it.
    await waitFor(() => expect(button).toHaveAttribute("aria-busy", "true"));
    expect(button).toHaveAttribute("aria-disabled", "true");
    await user.click(button);
    answer.resolve();

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toHaveLength(1);
  });

  it("says that the provider does not answer, and leaves the password form to use", async () => {
    const user = userEvent.setup();
    mockApi({ [METHODS]: () => methods(), [START]: () => apiFailure("unavailable") });
    renderAt("/login", options());

    await user.click(await providerButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Right now authentik does not answer. Try again in a moment, or sign in another way if you have one.",
    );
    expect(
      within(screen.getByRole("form", { name: "Password sign-in" })).getByRole("button"),
    ).toBeEnabled();
    expect(await providerButton()).toBeEnabled();
    expect(leaveForProvider).not.toHaveBeenCalled();
  });
});

describe("what the last attempt failed with", () => {
  it("is said in a sentence above the button", async () => {
    mockApi({ [METHODS]: () => methods() });
    renderAt("/login?sso=no_account", options());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "You are known to authentik, but you have no account here yet. Ask someone in a workspace for an invite link, and open it to join.",
    );
    expect(await providerButton()).toBeEnabled();
  });

  it("is a general sentence for a word nobody knows, and the word is not shown", async () => {
    mockApi({ [METHODS]: () => methods() });
    const { container } = renderAt(
      "/login?sso=%3Cimg%20src%3Dx%20onerror%3Dalert(1)%3E",
      options(),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      /did not work, and this page cannot say why/,
    );
    expect(container.querySelector("img")).toBeNull();
    expect(container).not.toHaveTextContent("onerror");
  });

  it("is still said when the server cannot name its provider", async () => {
    mockApi({ [METHODS]: () => apiFailure("internal") });
    renderAt("/login?sso=provider_unavailable", options());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      /^Right now the sign-in provider does not answer\./,
    );
  });

  it("is not read from the address of the page that a dialog happens to lie above", async () => {
    mockApi({ [METHODS]: () => methods() });
    renderAt("/account/security?sso=already_linked", options({ place: "dialog" }));

    await providerButton();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});

describe("going to the provider without a click", () => {
  const redirecting = () => methods({ redirect_to: "oidc" });

  it("happens on the plain sign-in page, once, and says where it is going", async () => {
    const api = mockApi({ [METHODS]: redirecting, [START]: () => ({ url: authorize }) });
    // Strict mode runs every effect twice, as a second drawing of the page would.
    const { router } = renderAt(
      "/login",
      <StrictMode>{options({ returnTo: "/w/family" })}</StrictMode>,
    );

    expect(await screen.findByRole("status")).toHaveTextContent("Taking you to authentik…");
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    await router.invalidate();

    expect(api.calls(START)).toEqual([
      {
        path: { provider: "oidc" },
        query: {},
        body: { purpose: "sign_in", return_to: "/w/family" },
      },
    ]);
    // Nobody pressed anything: Back must not land on a page that leaves again.
    expect(vi.mocked(leaveForProvider).mock.calls[0]?.[1]).toBe("replace");
    expect(passwordForm()).not.toBeInTheDocument();
  });

  it("starts at once at /login?with=oidc, wherever the server stands on going by itself", async () => {
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    renderAt("/login?with=oidc", options());

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toHaveLength(1);
  });

  it("can be stopped: the page then waits, and a page on its way is called off", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: redirecting, [START]: () => ({ url: authorize }) });
    renderAt("/login", options());
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());

    await user.click(screen.getByRole("button", { name: "Stay here" }));

    expect(stopLeaving).toHaveBeenCalledOnce();
    expect(await providerButton()).toBeEnabled();
    expect(passwordForm()).toBeInTheDocument();
    expect(screen.queryByText(/Taking you to/)).not.toBeInTheDocument();
    expect(api.calls(START)).toHaveLength(1);
  });

  it("is given up when the provider does not answer: the page says so and waits", async () => {
    const api = mockApi({ [METHODS]: redirecting, [START]: () => apiFailure("unavailable") });
    renderAt("/login", options());

    expect(await screen.findByRole("alert")).toHaveTextContent(/authentik does not answer\./);
    expect(passwordForm()).toBeInTheDocument();
    expect(await providerButton()).toBeEnabled();
    expect(api.calls(START)).toHaveLength(1);
    expect(leaveForProvider).not.toHaveBeenCalled();
  });

  it("does not happen in a tab that is reloaded after somebody signed out in another one", async () => {
    // The other tab, as `signOut()` leaves it.
    markSignedOut();
    const api = mockApi({ [METHODS]: redirecting, [START]: () => ({ url: authorize }) });
    renderAt("/login", options());

    expect(await providerButton()).toBeEnabled();
    expect(passwordForm()).toBeInTheDocument();
    expect(api.calls(START)).toEqual([]);
  });

  it.each(["/login?signed_out=true", "/login?sso=cancelled", "/login?password"])(
    "does not happen at %s",
    async (address) => {
      const api = mockApi({ [METHODS]: redirecting, [START]: () => ({ url: authorize }) });
      renderAt(address, options());

      await providerButton();
      expect(api.calls(START)).toEqual([]);
    },
  );

  it("never happens in the dialog, which says instead that the button leaves the page", async () => {
    const api = mockApi({ [METHODS]: redirecting, [START]: () => ({ url: authorize }) });
    renderAt("/w/family", options({ place: "dialog", returnTo: "/w/family" }));

    await providerButton();
    expect(screen.getByText(/leaves this page.*not saved/)).toBeInTheDocument();
    expect(api.calls(START)).toEqual([]);
  });
});
