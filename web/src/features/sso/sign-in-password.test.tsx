import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { leaveForProvider, stopLeaving } from "./leave";
import {
  METHODS,
  options,
  passwordForm,
  providerButton,
  START,
  typed,
} from "./sign-in-options.fixtures";
import { authorize, methods, renderAt } from "./testing";

vi.mock("./leave");

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
  vi.mocked(stopLeaving).mockReset();
});

describe("the password form, whatever the server says about providers", () => {
  it("is there at once at /login?password, before the server has said anything", async () => {
    const answer = deferred();
    mockApi({
      [METHODS]: async () => {
        await answer.promise;
        return methods({ password: "admins", redirect_to: "oidc" });
      },
    });
    renderAt("/login?password", options());

    // The server has said nothing yet, and will not until the test lets it.
    expect(await screen.findByRole("form", { name: "Password sign-in" })).toBeInTheDocument();
    const user = userEvent.setup();
    await user.type(typed(), "ana@");

    answer.resolve();
    // The same form, with what was typed, now below the provider and with its fold open.
    expect(await providerButton()).toBeEnabled();
    expect(typed()).toHaveValue("ana@");
    expect(screen.getByRole("button", { name: "Sign in with a password" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
  });

  it("comes after three seconds of waiting, stays when the answer comes, and nobody is sent away", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const answer = deferred();
    const api = mockApi({
      [METHODS]: async () => {
        await answer.promise;
        return methods({ password: "admins", redirect_to: "oidc" });
      },
      [START]: () => ({ url: authorize }),
    });
    const { container } = renderAt("/login", options());
    await waitFor(() => expect(container.querySelector("[aria-busy]")).not.toBeNull());
    expect(passwordForm()).not.toBeInTheDocument();

    await vi.advanceTimersByTimeAsync(3100);
    expect(await screen.findByRole("form", { name: "Password sign-in" })).toBeInTheDocument();
    // The answer is still awaited, where the provider's button may come.
    expect(container.querySelector("[aria-busy]")).not.toBeNull();
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    await user.type(typed(), "ana@");

    answer.resolve();
    expect(await providerButton()).toBeEnabled();
    vi.useRealTimers();
    expect(typed()).toHaveValue("ana@");
    expect(passwordForm()).toBeVisible();
    // Somebody is typing: the page does not leave under their hands.
    expect(api.calls(START)).toEqual([]);
  });

  it("keeps what was typed while the fold is closed and opened again", async () => {
    const user = userEvent.setup();
    mockApi({ [METHODS]: () => methods({ password: "admins" }) });
    renderAt("/login", options());

    const fold = await screen.findByRole("button", { name: "Sign in with a password" });
    await user.click(fold);
    await user.type(typed(), "ana@");
    await user.click(fold);
    expect(screen.getByRole("form", { name: "Password sign-in", hidden: true })).not.toBeVisible();
    await user.click(fold);

    expect(typed()).toHaveValue("ana@");
    expect(passwordForm()).toBeVisible();
  });

  it("stays as it is when asking the server again fails: what it said before still counts", async () => {
    const user = userEvent.setup();
    const api = mockApi({ [METHODS]: () => methods() });
    const { queryClient } = renderAt("/login", options());
    await providerButton();
    await user.type(typed(), "ana@");

    api.mock({ [METHODS]: () => apiFailure("unavailable") });
    await queryClient.invalidateQueries({ queryKey: keys.signInMethods });
    await waitFor(() => expect(api.calls(METHODS)).toHaveLength(2));

    expect(await providerButton()).toBeEnabled();
    expect(typed()).toHaveValue("ana@");
    expect(screen.queryByText(/could not say whether/)).not.toBeInTheDocument();
  });

  it("keeps what was typed when the server answers after all, and then sends nobody away", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      [METHODS]: () => apiFailure("internal"),
      [START]: () => ({ url: authorize }),
    });
    renderAt("/login", options());
    await screen.findByRole("button", { name: "Ask again" });
    await user.type(typed(), "ana@");

    api.mock({ [METHODS]: () => methods({ redirect_to: "oidc" }) });
    await user.click(screen.getByRole("button", { name: "Ask again" }));

    expect(await providerButton()).toBeEnabled();
    expect(typed()).toHaveValue("ana@");
    expect(api.calls(START)).toEqual([]);
  });
});

describe("an account that exists and is not connected, where passwords are for admins", () => {
  it("opens the password form and says that the password connects the account", async () => {
    mockApi({ [METHODS]: () => methods({ password: "admins" }) });
    renderAt("/login?sso=email_taken", options());

    expect(await screen.findByRole("form", { name: "Password sign-in" })).toBeVisible();
    expect(screen.getByRole("button", { name: "Sign in with a password" })).toHaveAttribute(
      "aria-expanded",
      "true",
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      /not connected to authentik\. Type your password/,
    );
    expect(
      screen.getByText(
        /your password still does one thing: it connects the account you have to authentik/,
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Everyone else uses authentik/)).not.toBeInTheDocument();
  });
});
