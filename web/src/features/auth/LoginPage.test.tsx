import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { markSignOutOwed, signOutOwed } from "@/lib/signed-out";
import { readStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPerson } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

// The one place that sends the browser to another site, which a test must not do.
vi.mock("@/features/sso/leave", () => ({ leaveForProvider: vi.fn(), stopLeaving: vi.fn() }));

const anonymous = () => ({ state: "anonymous" }) as const;

async function open(path = "/login") {
  const app = renderApp(path);
  await screen.findByRole("heading", { level: 1, name: "Sign in" });
  // Nothing is offered before the server has said which ways in it has.
  await screen.findByLabelText("Email address");
  return { ...app, user: userEvent.setup() };
}

async function fillIn(user: ReturnType<typeof userEvent.setup>, password = "correct horse") {
  await user.type(screen.getByLabelText("Email address"), "ana@example.org");
  await user.type(screen.getByLabelText("Password"), password);
}

const signInButton = () => screen.getByRole("button", { name: "Sign in" });

describe("the sign-in page", () => {
  it("sends what was typed, and leads on into the app as that person", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => aPerson(),
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(signInButton());

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    expect(api.calls("POST /api/auth/login")).toEqual([
      {
        path: null,
        query: {},
        body: { email: "ana@example.org", password: "correct horse", kind: "browser" },
      },
    ]);
    // The answer of the sign-in is who is signed in: nobody is asked a second time.
    expect(api.calls("GET /api/session")).toHaveLength(1);
    expect(readStored("person")).toBe(aPerson().user_id);
  });

  it("leads on to the page the person was on their way to", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => aPerson(),
    });
    const { user, router } = await open("/login?next=%2Fw%2Ffamily%2Fsettings%2Fmembers");
    await fillIn(user);
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family/settings/members"));
  });

  it("takes the address without the spaces around it, and the password as it is", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => aPerson(),
    });
    const { user } = await open();
    await user.type(screen.getByLabelText("Email address"), "  ana@example.org ");
    await user.type(screen.getByLabelText("Password"), " two  spaces ");
    await user.click(signInButton());
    await waitFor(() =>
      expect(api.calls("POST /api/auth/login")[0]?.body).toEqual({
        email: "ana@example.org",
        password: " two  spaces ",
        kind: "browser",
      }),
    );
  });

  it("is named by its heading, and tells a password manager what each field is", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    await open();
    expect(screen.getByRole("main")).toContainElement(screen.getByRole("heading", { level: 1 }));
    expect(document.title).toBe("Sign in · Zettel");
    expect(screen.getByLabelText("Email address")).toHaveAttribute("autocomplete", "username");
    expect(screen.getByLabelText("Email address")).toHaveAttribute("type", "email");
    expect(screen.getByLabelText("Password")).toHaveAttribute("autocomplete", "current-password");
  });

  it("asks for what is missing before it bothers the server", async () => {
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => aPerson(),
    });
    const { user } = await open();
    await user.click(signInButton());
    expect(screen.getByLabelText("Email address")).toHaveAccessibleDescription(
      "Enter your email address.",
    );

    await user.type(screen.getByLabelText("Email address"), "ana@example.org");
    await user.click(signInButton());
    expect(screen.getByLabelText("Password")).toHaveAccessibleDescription("Enter your password.");
    // Where the next keystroke belongs.
    expect(screen.getByLabelText("Password")).toHaveFocus();
    expect(screen.getByLabelText("Email address")).toBeValid();
    expect(api.calls("POST /api/auth/login")).toEqual([]);
  });

  it("says that address and password do not match, and keeps what was typed", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => apiFailure("invalid_credentials"),
    });
    const { user } = await open();
    await fillIn(user, "wrong");
    await user.click(signInButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "That email address and password do not match. Check both, then try again.",
    );
    expect(screen.getByLabelText("Email address")).toHaveValue("ana@example.org");
    expect(screen.getByLabelText("Password")).toHaveValue("wrong");
    // Said in the form, and not in a toast as well.
    expect(screen.getAllByText(/do not match/)).toHaveLength(1);
  });

  it("shows a message next to the input the server names", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () =>
        apiFailure("bad_request", { field: "email", message: "not an email address" }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(signInButton());

    const email = screen.getByLabelText("Email address");
    await waitFor(() => expect(email).toHaveAccessibleDescription("Not an email address"));
    expect(email).toBeInvalid();
    expect(screen.getByLabelText("Password")).toBeValid();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says how long to wait after too many attempts, and holds the button until then", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => apiFailure("rate_limited", { retryAfter: 30 }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(signInButton());

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many attempts. Wait 30 seconds, then try again.",
    );
    expect(signInButton()).toHaveAttribute("aria-disabled", "true");
  });

  it("cannot be sent twice while the server is answering", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": async () => {
        await answer.promise;
        return aPerson();
      },
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(signInButton());

    await waitFor(() => expect(signInButton()).toHaveAttribute("aria-busy", "true"));
    expect(signInButton()).toHaveAttribute("aria-disabled", "true");
    await user.click(signInButton());
    await user.keyboard("{Enter}");
    expect(api.calls("POST /api/auth/login")).toHaveLength(1);

    answer.resolve();
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
  });

  it("says so when the server cannot be reached, in the form", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
      "POST /api/auth/login": () => apiFailure("unavailable"),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(signInButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Something went wrong on the server. Try again.",
    );
    expect(screen.getAllByText(/went wrong on the server/)).toHaveLength(1);
  });

  it("offers to connect the provider when the password is right and the server takes none", async () => {
    const authentik = { key: "oidc", name: "authentik", sign_out_url: null };
    const api = mockApi({
      "GET /api/session": anonymous,
      "GET /api/auth/methods": () => ({
        password: "admins",
        new_accounts: "invited",
        providers: [authentik],
        redirect_to: null,
      }),
      "POST /api/auth/login": () => apiFailure("password_sign_in_off"),
      "POST /api/auth/sso/{provider}/start": () => ({ url: "https://sso.example.org/authorize" }),
    });
    // The address for a day without the provider: the form is open, and nobody is sent away.
    const { user } = await open("/login?password");
    await fillIn(user, " two  spaces ");
    await user.click(signInButton());

    await user.click(await screen.findByRole("button", { name: "Connect authentik to continue" }));
    // Said once, by what offers the way on.
    expect(screen.queryByText(/mocked password_sign_in_off/i)).not.toBeInTheDocument();
    await waitFor(() =>
      expect(api.calls("POST /api/auth/sso/{provider}/start")).toEqual([
        {
          path: { provider: "oidc" },
          query: {},
          body: { purpose: "password_link", email: "ana@example.org", password: " two  spaces " },
        },
      ]),
    );
    // Before the page leaves, the form forgets the password: Back would bring it back.
    await waitFor(() => expect(screen.getByLabelText("Password")).toHaveValue(""));
  });

  it("says what the server says when no provider is known to connect", async () => {
    mockApi({
      "GET /api/session": anonymous,
      // The form shows all the same: it needs none of this.
      "GET /api/auth/methods": () => apiFailure("unavailable"),
      "POST /api/auth/login": () =>
        apiFailure("password_sign_in_off", { message: "this account signs in another way" }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(signInButton());
    expect(await screen.findByRole("alert")).toHaveTextContent("This account signs in another way");
  });

  describe("for somebody without an account", () => {
    const authentik = { key: "oidc", name: "authentik", sign_out_url: null };
    const offering = (newAccounts: "invited" | "anyone") => ({
      "GET /api/session": anonymous,
      "GET /api/auth/methods": () => ({
        password: "everyone" as const,
        new_accounts: newAccounts,
        providers: [authentik],
        redirect_to: null,
      }),
    });

    it("says that accounts come from invites where they do", async () => {
      mockApi(offering("invited"));
      await open();
      expect(screen.getByText(/Accounts are made from invite links/)).toBeInTheDocument();
    });

    it("says that the provider makes one where it does, and nothing about invites", async () => {
      mockApi(offering("anyone"));
      await open();
      expect(
        screen.getByText("No account yet? Continue with authentik, and one is made for you."),
      ).toBeInTheDocument();
      expect(screen.queryByText(/invite/i)).not.toBeInTheDocument();
    });

    it("says nothing while the server has not said which it is", async () => {
      mockApi({
        "GET /api/session": anonymous,
        "GET /api/auth/methods": () => apiFailure("unavailable"),
      });
      await open();
      expect(screen.queryByText(/No account yet/)).not.toBeInTheDocument();
    });

    it("is told once to ask for an invite, by what says why the provider did not let them in", async () => {
      mockApi(offering("invited"));
      await open("/login?sso=no_account");
      expect(screen.getAllByText(/invite link/)).toHaveLength(1);
      expect(screen.queryByText(/No account yet\?/)).not.toBeInTheDocument();
    });
  });

  it("tells someone who just signed out that it worked", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    await open("/login?signed_out=true");
    expect(screen.getByText("You are signed out of Zettel.")).toBeInTheDocument();
  });

  it("says so when the server could not be told of the sign-out, and asks it nothing else", async () => {
    markSignOutOwed();
    const api = mockApi({
      "GET /api/auth/methods": passwordOnly,
      "POST /api/auth/logout": () => apiFailure("unavailable"),
    });
    await open("/login?signed_out=true");
    expect(await screen.findByText("You are signed out in this browser")).toBeInTheDocument();
    expect(screen.getByText(/may still hold your session/)).toBeInTheDocument();
    expect(screen.queryByText("You are signed out of Zettel.")).not.toBeInTheDocument();
    expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
  });

  it("is there at once after a sign-out, and says nothing of the server while it is being told", async () => {
    markSignOutOwed();
    let answer: (value: null) => void = () => undefined;
    const told = new Promise<null>((resolve) => {
      answer = resolve;
    });
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "POST /api/auth/logout": () => told,
    });
    await open("/login?signed_out=true");
    expect(screen.getByText("You are signed out of Zettel.")).toBeInTheDocument();
    expect(screen.queryByText("You are signed out in this browser")).not.toBeInTheDocument();
    answer(null);
    await waitFor(() => expect(signOutOwed()).toBe(false));
    expect(screen.getByText("You are signed out of Zettel.")).toBeInTheDocument();
  });

  it("says how to get a new password and an account, since nobody can make their own", async () => {
    mockApi({
      "GET /api/auth/methods": passwordOnly,
      "GET /api/session": anonymous,
    });
    const { user } = await open();
    await user.click(screen.getByText("Forgot your password?"));
    expect(screen.getByText(/Ask an admin of this server for a reset link/)).toBeVisible();
    expect(screen.getByText(/Accounts are made from invite links/)).toBeInTheDocument();
  });
});
