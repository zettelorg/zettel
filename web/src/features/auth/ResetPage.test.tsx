import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

import { resetLink } from "./use-reset";

const token = "7c".repeat(32);

// The page keeps the token of its link for as long as the document lives.
afterEach(() => {
  resetLink.forget();
});
const anonymous = () => ({ state: "anonymous" }) as const;
/** The password is set, for an account that can be signed in to. */
const done = () => ({ account: "enabled" }) as const;

async function open(path = `/reset#${token}`) {
  const app = renderApp(path);
  await screen.findByRole("heading", { level: 1 });
  return { ...app, user: userEvent.setup() };
}

const password = () => screen.getByLabelText("New password");
const button = () => screen.getByRole("button", { name: "Change password" });

describe("choosing a new password", () => {
  it("sends the password with the token of the link, and says what was done only then", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": async () => {
        await answer.promise;
        return done();
      },
    });
    const { user } = await open();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Choose a new password");
    await user.type(password(), "correct horse battery");
    await user.click(button());

    await waitFor(() => expect(button()).toHaveAttribute("aria-busy", "true"));
    expect(screen.queryByText(/password is changed/i)).not.toBeInTheDocument();
    await user.click(button());
    answer.resolve();

    expect(
      await screen.findByRole("heading", { level: 1, name: "Your password is changed" }),
    ).toBeInTheDocument();
    expect(api.calls("POST /api/auth/password-reset")).toEqual([
      { path: null, query: {}, body: { token, password: "correct horse battery" } },
    ]);
    // What else it did, which nobody would guess.
    expect(screen.getByText(/signed out everywhere/)).toBeInTheDocument();
    expect(screen.getByText(/API tokens were deleted too/)).toBeInTheDocument();
    expect(screen.getByText(/invites you had made .* were cancelled/)).toBeInTheDocument();
    expect(
      screen.getByText(
        /connected to a sign-in provider, it no longer is.*connect the provider again/,
      ),
    ).toBeInTheDocument();
    // The form is gone, so focus goes to what replaced it, which is then read out.
    await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveFocus());
    // The address that has the password form also where only admins may use it.
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
      "href",
      "/login?password=true",
    );
  });

  it("says that it is done when only the answer got lost, and not to ask for a new link", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": () => apiFailure("already_done"),
    });
    const { user } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    expect(
      await screen.findByRole("heading", { level: 1, name: "Your password is changed" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Sign in with the new password/)).toBeInTheDocument();
    // Whether the account is enabled got lost as well.
    expect(screen.getByText(/your account is disabled: ask an admin/)).toBeInTheDocument();
    expect(screen.queryByText(/no longer works/)).not.toBeInTheDocument();
  });

  it("warns about what it does before it is done", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    await open();
    expect(
      screen.getByText(
        /signs you out everywhere, deletes your API tokens and cancels the invites you made/,
      ),
    ).toBeVisible();
    expect(
      screen.getByText(/connected to a sign-in provider, it is disconnected as well/),
    ).toBeVisible();
    // Nothing happened yet: focus stays where the browser put it.
    expect(document.body).toHaveFocus();
  });

  it("takes the token out of the address, and offers to make a password", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    const { router } = await open();
    await waitFor(() => expect(router.state.location.href).toBe("/reset"));
    expect(password()).toHaveAttribute("autocomplete", "new-password");
    expect(screen.getByRole("main")).toContainElement(screen.getByRole("heading", { level: 1 }));
    expect(document.title).toBe("Choose a new password · Zettel");
  });

  it("asks for a longer password before it bothers the server", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": done,
    });
    const { user } = await open();
    await user.type(password(), "short");
    await user.click(button());
    expect(password()).toHaveAccessibleDescription("At least 10 characters. This one has 5.");
    expect(api.calls("POST /api/auth/password-reset")).toEqual([]);
  });

  it("shows what the server says about the password next to it", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": () =>
        apiFailure("bad_request", { field: "password", message: "is too easy to guess" }),
    });
    const { user } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    await waitFor(() => expect(password()).toBeInvalid());
    expect(password()).toHaveAccessibleDescription(/Is too easy to guess/);
  });

  it("says how long to wait after too many attempts", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": () => apiFailure("rate_limited", { retryAfter: 10 }),
    });
    const { user } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many attempts. Wait 10 seconds, then try again.",
    );
    expect(button()).toHaveAttribute("aria-disabled", "true");
  });

  it("asks who is signed in afresh afterwards, because the reset signed everybody out", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => signedIn(),
      "POST /api/auth/password-reset": done,
    });
    const { user } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    await screen.findByRole("heading", { level: 1, name: "Your password is changed" });

    // This browser was signed in to the account, and no longer is.
    api.mock({ "GET /api/session": anonymous });
    await user.click(screen.getByRole("link", { name: "Sign in" }));
    expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeInTheDocument();
    expect(api.calls("GET /api/session")).toHaveLength(2);
  });
});

describe("a new password for an account that is disabled", () => {
  it("says that it is set and who has to enable the account, and offers no sign-in that would fail", async () => {
    mockApi({
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": () => ({ account: "disabled" }),
    });
    const { user } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());

    const heading = await screen.findByRole("heading", {
      level: 1,
      name: "Your new password is set",
    });
    await waitFor(() => expect(heading).toHaveFocus());
    expect(
      screen.getByText(/an admin of this server has to enable it before you can sign in/),
    ).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Sign in" })).not.toBeInTheDocument();
    expect(screen.queryByText(/Sign in with the new password/)).not.toBeInTheDocument();
  });
});

describe("another reset link, pasted into the same tab", () => {
  const other = "9d".repeat(32);

  it("gets the form again after a link that no longer worked", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": () => apiFailure("link_invalid"),
    });
    const { user, router } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    await screen.findByRole("heading", { level: 1, name: "This reset link no longer works" });

    api.mock({ "POST /api/auth/password-reset": done });
    act(() => router.history.push(`/reset#${other}`));
    expect(await screen.findByLabelText("New password")).toHaveValue("");
    await user.type(password(), "another good passphrase");
    await user.click(button());
    await screen.findByRole("heading", { level: 1, name: "Your password is changed" });
    expect(api.calls("POST /api/auth/password-reset")[1]?.body).toEqual({
      token: other,
      password: "another good passphrase",
    });
  });

  it("gets the form again after a link that was used here", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": done,
    });
    const { user, router } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    await screen.findByRole("heading", { level: 1, name: "Your password is changed" });

    act(() => router.history.push(`/reset#${other}`));
    expect(await screen.findByLabelText("New password")).toBeInTheDocument();
  });
});

describe("a reset link opened while the server does not answer", () => {
  it("loses its token from the address all the same, and keeps it for another try", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": () => apiFailure("unavailable"),
    });
    const { user, router } = await open();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Something went wrong");
    expect(router.state.location.href).toBe("/reset");
    expect(router.history.length).toBe(1);

    api.mock({ "GET /api/session": anonymous, "POST /api/auth/password-reset": done });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await user.type(await screen.findByLabelText("New password"), "correct horse battery");
    await user.click(button());
    await screen.findByRole("heading", { level: 1, name: "Your password is changed" });
    expect(api.calls("POST /api/auth/password-reset")[0]?.body).toMatchObject({ token });
  });
});

describe("a reset link that cannot be used", () => {
  it.each([
    ["without a token", "/reset"],
    ["cut short", "/reset#7c7c"],
  ])("says so when it is %s, and who makes a new one", async (_what, path) => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    await open(path);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "This reset link is not complete",
    );
    expect(screen.getByText(/Copy the whole link/)).toBeInTheDocument();
    expect(screen.queryByLabelText("New password")).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to sign in" })).toHaveAttribute("href", "/login");
  });

  it("says who makes a new one when the server no longer takes it", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/password-reset": () => apiFailure("link_invalid"),
    });
    const { user } = await open();
    await user.type(password(), "correct horse battery");
    await user.click(button());
    expect(
      await screen.findByRole("heading", { level: 1, name: "This reset link no longer works" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Ask an admin of this server for a new one/)).toBeInTheDocument();
    expect(screen.queryByLabelText("New password")).not.toBeInTheDocument();
  });
});
