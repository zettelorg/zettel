import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AppSignInQuestion } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { AppSignInPage } from "./app-page";
import { leaveForApp, leaveForProvider } from "./leave";
import { METHODS, START } from "./sign-in-options.fixtures";
import { authorize, methods, renderAt } from "./testing";

vi.mock("./leave");

const APP = "/api/auth/app";
const hex = (pair: string) => pair.repeat(32);
const added = `challenge=${hex("ab")}&state=${hex("cd")}&port=49152`;
const back = `http://127.0.0.1:49152/?state=${hex("cd")}`;

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
  vi.mocked(leaveForApp).mockReset();
});

describe("the page that the desktop app opens in the browser", () => {
  const open = (search: string, handlers: MockHandlers = {}) => {
    const api = mockApi({
      "GET /api/session": () => ({ state: "anonymous" }) as const,
      [METHODS]: () => methods(),
      [START]: () => ({ url: authorize }),
      ...handlers,
    });
    // The app's own router: a screen sees of its address only what its route has declared.
    renderApp(`/app-sign-in?${search}`);
    return { api, user: userEvent.setup() };
  };

  it("goes to the provider at once and once, for the app", async () => {
    const { api } = open(`provider=oidc&purpose=again&${added}`);
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());

    expect(api.calls(START).map(({ body }) => body)).toEqual([
      {
        purpose: "app",
        app: { purpose: "again", challenge: hex("ab"), state: hex("cd"), port: 49152 },
      },
    ]);
    // Back does not land on a page that leaves again.
    expect(vi.mocked(leaveForProvider).mock.calls[0]?.[1]).toBe("replace");
  });

  it("goes once, also when it is drawn twice", async () => {
    const api = mockApi({ [METHODS]: () => methods(), [START]: () => ({ url: authorize }) });
    const page = (
      <StrictMode>
        <AppSignInPage />
      </StrictMode>
    );
    renderAt(`/app-sign-in?provider=oidc&purpose=sign_in&${added}`, page);
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toHaveLength(1);
  });

  it("signs in in the window of an app that does not know this address", async () => {
    const { api } = open("provider=oidc&purpose=sign_in&next=%2Fw%2Ffamily");
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START).map(({ body }) => body)).toEqual([
      { purpose: "sign_in", return_to: "/w/family" },
    ]);
  });

  it("says why it could not, and tries again for a press", async () => {
    const { api, user } = open(`provider=oidc&purpose=sign_in&${added}`, {
      [START]: () => apiFailure("unavailable"),
    });
    expect(await screen.findByRole("alert")).toHaveTextContent(/does not answer/);
    expect(leaveForProvider).not.toHaveBeenCalled();

    api.mock({ [START]: () => ({ url: authorize }) });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
  });

  it("does nothing at an address that is not whole", async () => {
    const { api } = open("provider=oidc&purpose=sign_in&port=49152");
    expect(await screen.findByText(/does not say what to do/)).toBeInTheDocument();
    expect(api.calls(START)).toEqual([]);
  });
});

describe("the question whether to let the app in", () => {
  const asked = (changes: Partial<AppSignInQuestion> = {}): AppSignInQuestion => ({
    id: testId("AppSignInId", 1),
    purpose: "sign_in",
    provider: "authentik",
    who: "ana@example.org",
    ...changes,
  });

  /** Somebody else is signed in in this browser, which nothing here asks about or changes. */
  function open(handlers: MockHandlers = {}) {
    const api = mockApi({
      "GET /api/session": () => signedIn({ email: "ben@example.org" }),
      [`GET ${APP}`]: () => asked(),
      [`POST ${APP}`]: () => ({ url: `${back}&code=${hex("ef")}` }),
      ...handlers,
    });
    renderApp("/app-sign-in/question");
    return { api, user: userEvent.setup() };
  }
  const press = async (user: ReturnType<typeof userEvent.setup>, name: string) =>
    user.click(await screen.findByRole("button", { name }));

  it("names who it is, and nothing goes to the app before a yes", async () => {
    const { api, user } = open();
    const yes = await screen.findByRole("button", { name: "Sign in" });
    expect(screen.getByRole("main")).toHaveTextContent(
      "Sign in to the Zettel app on this computer as ana@example.org?",
    );
    expect(api.calls(`POST ${APP}`)).toEqual([]);
    expect(leaveForApp).not.toHaveBeenCalled();

    await user.click(yes);
    expect(await screen.findByText("You can close this tab.")).toBeInTheDocument();
    expect(api.calls(`POST ${APP}`).map(({ body }) => body)).toEqual([
      { id: testId("AppSignInId", 1), answer: "yes" },
    ]);
    const [to] = vi.mocked(leaveForApp).mock.calls;
    expect(to?.[0].href).toBe(`${back}&code=${hex("ef")}`);
  });

  it("tells the app of a no as well", async () => {
    const { api, user } = open({ [`POST ${APP}`]: () => ({ url: `${back}&error=cancelled` }) });
    await press(user, "Cancel");
    await waitFor(() => expect(leaveForApp).toHaveBeenCalledOnce());
    expect(api.calls(`POST ${APP}`).map(({ body }) => body)).toEqual([
      { id: testId("AppSignInId", 1), answer: "no" },
    ]);
  });

  it.each([
    ["again", "Confirm", /that it is you as ana@example\.org\?/],
    ["link", "Go on", /asks before it connects them/],
  ] as const)("says what a yes is for: %s", async (purpose, name, text) => {
    open({ [`GET ${APP}`]: () => asked({ purpose }) });
    expect(await screen.findByRole("button", { name })).toBeEnabled();
    expect(screen.getByRole("main")).toHaveTextContent(text);
  });

  it("has words for somebody whose address nobody knows", async () => {
    open({ [`GET ${APP}`]: () => asked({ who: null }) });
    expect(await screen.findByText("the person authentik knows")).toBeInTheDocument();
  });

  it.each(["GET", "POST"] as const)("is closed once %s finds none", async (method) => {
    const { user } = open({ [`${method} ${APP}`]: () => apiFailure("not_found") });
    if (method === "POST") await press(user, "Sign in");
    expect(
      await screen.findByRole("heading", { name: "This question is no longer open" }),
    ).toBeInTheDocument();
    expect(leaveForApp).not.toHaveBeenCalled();
  });

  it("goes nowhere but to this computer", async () => {
    const { user } = open({ [`POST ${APP}`]: () => ({ url: "https://evil.test/?code=x" }) });
    await press(user, "Sign in");
    expect(await screen.findByText(/nothing was opened/)).toBeInTheDocument();
    expect(leaveForApp).not.toHaveBeenCalled();
  });
});
