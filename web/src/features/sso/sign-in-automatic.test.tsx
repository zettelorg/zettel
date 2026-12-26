import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { markSignedOut } from "@/lib/signed-out";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { leaveForProvider, stopLeaving } from "./leave";
import {
  METHODS,
  options,
  passwordForm,
  providerButton,
  typed,
  START,
} from "./sign-in-options.fixtures";
import { authorize, methods, renderAt } from "./testing";

vi.mock("./leave");

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
  vi.mocked(stopLeaving).mockReset();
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

  it("happens as well when the page has the server's answer before its screens are drawn", async () => {
    // The first code of a page asks what the server offers, next to who is signed in.
    const api = mockApi({ [START]: () => ({ url: authorize }) });
    renderAt("/login", options(), (client) => {
      client.setQueryData(keys.signInMethods, methods({ redirect_to: "oidc" }));
    });

    expect(await screen.findByRole("status")).toHaveTextContent("Taking you to authentik…");
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toHaveLength(1);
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

  it("is over once it has failed: a click afterwards keeps the form, and what was typed into it", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const api = mockApi({ [METHODS]: redirecting, [START]: () => apiFailure("unavailable") });
    renderAt("/login", options());
    await screen.findByRole("alert");
    await user.type(typed(), "ana@");

    api.mock({
      [START]: async () => {
        await answer.promise;
        return { url: authorize };
      },
    });
    const button = await providerButton();
    await user.click(button);

    await waitFor(() => expect(button).toHaveAttribute("aria-busy", "true"));
    expect(screen.queryByText(/Taking you to/)).not.toBeInTheDocument();
    expect(typed()).toHaveValue("ana@");
    expect(button).toHaveFocus();
    answer.resolve();
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
  });

  it("stays stopped in this tab: coming back to the page does not leave again", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: redirecting, [START]: () => ({ url: authorize }) });
    const first = renderAt("/login", options());
    await user.click(await screen.findByRole("button", { name: "Stay here" }));
    await providerButton();
    first.unmount();

    // Back from the provider, to a page that the browser draws anew.
    renderAt("/login", options());

    expect(await providerButton()).toBeEnabled();
    expect(screen.queryByText(/Taking you to/)).not.toBeInTheDocument();
    expect(api.calls(START)).toHaveLength(1);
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

describe("a browser that somebody signed out of", () => {
  it("says on the sign-in page as whom the provider's button would sign in", async () => {
    markSignedOut();
    mockApi({ [METHODS]: () => methods() });
    renderAt("/login", options());

    expect(await screen.findByRole("note")).toHaveTextContent(
      "Somebody signed out of Zettel in this browser, and it may still be signed in to authentik. “Continue with authentik” would then sign in as whoever used authentik here last. If that was not you, sign out of authentik first.",
    );
  });

  it("says only what went wrong after a failure at the provider, which is the news then", async () => {
    markSignedOut();
    mockApi({ [METHODS]: () => methods() });
    renderAt("/login?sso=provider_refused", options());

    await providerButton();
    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(screen.queryByText(/Somebody signed out of Zettel/)).not.toBeInTheDocument();
  });

  it("leaves that to the page when the address says that they signed out just now, and to nobody in the dialog", async () => {
    markSignedOut();
    mockApi({ [METHODS]: () => methods() });
    const page = renderAt("/login?signed_out=true", options());
    await providerButton();
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
    page.unmount();

    renderAt("/w/family", options({ place: "dialog" }));
    await providerButton();
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });
});

describe("going to the provider, decided once for a visit", () => {
  it("is not decided again when the server later says something else", async () => {
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    const { queryClient } = renderAt("/login", options());
    await providerButton();

    api.mock({ [METHODS]: () => methods({ redirect_to: "oidc" }) });
    await queryClient.invalidateQueries({ queryKey: keys.signInMethods });
    await waitFor(() => expect(api.calls(METHODS)).toHaveLength(2));
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(api.calls(START)).toEqual([]);
    expect(await providerButton()).toBeEnabled();
  });

  it("leaves focus on the ways to sign in after somebody said to stay", async () => {
    const user = userEvent.setup();
    mockApi({
      [METHODS]: () => methods({ redirect_to: "oidc" }),
      [START]: () => ({ url: authorize }),
    });
    renderAt("/login", options());

    await user.click(await screen.findByRole("button", { name: "Stay here" }));

    await waitFor(() =>
      expect(screen.getByRole("group", { name: "Ways to sign in" })).toHaveFocus(),
    );
  });
});
