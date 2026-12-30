import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import type { PendingConnection } from "@/api/types";
import { leaveFor } from "@/lib/leave";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { emptySettings } from "@/test/settings";
import { passwordOnly } from "@/test/sign-in";

import { accountSignIn, linked, notLinked, signInMethod } from "./testing";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const CONNECT = "/api/auth/connect";
const LIST = "GET /api/me/sign-in";

beforeEach(() => {
  vi.mocked(leaveFor).mockReset();
});

function waiting(changes: Partial<PendingConnection> = {}): PendingConnection {
  return {
    id: testId("ConnectionId", 1),
    kind: "link",
    provider: "authentik",
    provider_email: "ana@example.org",
    account_email: "ana@home.example",
    replaces_unused: false,
    ...changes,
  };
}

/** Ana is signed in and came back from authentik, unless `handlers` say otherwise. */
function open(handlers: MockHandlers = {}) {
  const api = mockApi({
    // A yes or a no leads back to the security page.
    ...emptySettings,
    "GET /api/session": () => signedIn({ email: "ana@home.example" }),
    [`GET ${CONNECT}`]: () => waiting(),
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderApp("/connect") };
}

const anonymous = () => ({ state: "anonymous" }) as const;
/** The question is on screen once its buttons are: the page has the same name while it loads. */
const question = () => screen.findByRole("button", { name: /^Connect/ });

describe("the question before an account is connected", () => {
  it("shows whose account at the provider it is, and which account here", async () => {
    open();

    await question();
    const main = screen.getByRole("main");
    expect(main).toHaveTextContent(
      "Connect ana@example.org from authentik to your Zettel account ana@home.example?",
    );
    expect(main).toHaveTextContent(
      /whoever signs in to authentik as ana@example.org gets into this Zettel account/,
    );
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Connect your account");
    expect(document.title).toBe("Connect your account · Zettel");
    // Nothing is chosen for the person: Enter on arrival connects nothing.
    expect(screen.getByRole("button", { name: "Connect" })).not.toHaveFocus();
  });

  it("says that an account which nobody has used ends with it", async () => {
    open({ [`GET ${CONNECT}`]: () => waiting({ replaces_unused: true }) });
    await question();
    expect(screen.getByRole("main")).toHaveTextContent(
      /a second account for you, which nobody has used\. It is disabled with this/,
    );
  });

  it("says so when the provider named no address, and what to check instead", async () => {
    open({ [`GET ${CONNECT}`]: () => waiting({ provider_email: null }) });

    await question();
    const main = screen.getByRole("main");
    expect(main).toHaveTextContent("Connect authentik to your Zettel account ana@home.example?");
    expect(main).toHaveTextContent(/authentik did not say which address it knows you by/);
  });

  it("asks nothing of the server until somebody answers", async () => {
    const { api } = open();
    await question();
    expect(api.calls(`POST ${CONNECT}`)).toEqual([]);
    expect(api.calls(`DELETE ${CONNECT}`)).toEqual([]);
  });
});

describe("answering yes", () => {
  it("names the question that was shown", async () => {
    const { api, user } = open({ [`POST ${CONNECT}`]: () => null });

    await question();
    await user.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() =>
      expect(api.calls(`POST ${CONNECT}`)).toEqual([
        { path: null, query: {}, body: { id: testId("ConnectionId", 1) } },
      ]),
    );
  });

  it("goes back to the security page after a connection, which lists it from then on", async () => {
    // The server lists the connection once it is made, and answers that question when the test says.
    let connected = false;
    const listed = deferred();
    const { api, user, router, queryClient } = open({
      [`POST ${CONNECT}`]: () => {
        connected = true;
        return null;
      },
      [LIST]: async () => {
        await listed.promise;
        return accountSignIn(connected ? linked() : notLinked);
      },
    });
    // What the security page knew when the person left it for authentik.
    queryClient.setQueryData(keys.accountSignIn, accountSignIn(notLinked));

    await question();
    await user.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/account/security"));
    expect(await screen.findByText("authentik is connected")).toBeInTheDocument();
    // The old list is not taken for the new one: it is shown while the server is asked again.
    expect(await signInMethod("authentik")).toHaveTextContent("Not connected.");
    expect(queryClient.getQueryState(keys.accountSignIn)?.isInvalidated).toBe(true);
    await waitFor(() => expect(api.calls(LIST)).toHaveLength(1));
    listed.resolve();
    await waitFor(async () =>
      expect(await signInMethod("authentik")).toHaveTextContent("Connected"),
    );
    expect(await signInMethod("authentik")).toHaveTextContent("ana@example.org");
    expect(leaveFor).not.toHaveBeenCalled();
  });

  it("starts the app as after any sign-in when the connection signs the person in", async () => {
    const { api, user } = open({
      "GET /api/session": anonymous,
      [`GET ${CONNECT}`]: () => waiting({ kind: "sign_in" }),
      [`POST ${CONNECT}`]: () => null,
    });

    await question();
    await user.click(screen.getByRole("button", { name: "Connect and sign in" }));

    // A new document: it asks who is signed in, and erases what somebody else left in the browser.
    await waitFor(() => expect(leaveFor).toHaveBeenCalledExactlyOnceWith("/"));
    expect(api.calls(`POST ${CONNECT}`)).toHaveLength(1);
  });

  it("is sent once, however often the button is pressed", async () => {
    const answer = deferred();
    const { api, user } = open({
      [`POST ${CONNECT}`]: async () => {
        await answer.promise;
        return null;
      },
    });

    await question();
    const connect = screen.getByRole("button", { name: "Connect" });
    await user.click(connect);
    await waitFor(() => expect(connect).toHaveAttribute("aria-busy", "true"));
    await user.click(connect);
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
    answer.resolve();

    await waitFor(() => expect(api.calls(`POST ${CONNECT}`)).toHaveLength(1));
  });

  it("says that nothing was connected when the account at the provider is somebody else's here", async () => {
    const { user } = open({ [`POST ${CONNECT}`]: () => apiFailure("conflict") });

    await question();
    await user.click(screen.getByRole("button", { name: "Connect" }));

    expect(
      await screen.findByRole("heading", { level: 1, name: "Nothing was connected" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("main")).toHaveTextContent(
      /this authentik account, or your account here, is connected already/,
    );
    expect(screen.getByRole("main")).toHaveTextContent(/Ask an admin of this server/);
    expect(screen.queryByRole("button", { name: "Connect" })).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Back to your sign-in methods" })).toHaveAttribute(
      "href",
      "/account/security",
    );
    // The button that had focus is gone. The heading that says what came of it gets it.
    expect(screen.getByRole("heading", { level: 1, name: "Nothing was connected" })).toHaveFocus();
  });

  it("says that the person who asked is no longer signed in, without a dialog that cannot help", async () => {
    const { user } = open({ [`POST ${CONNECT}`]: () => apiFailure("unauthenticated") });

    await question();
    await user.click(screen.getByRole("button", { name: "Connect" }));

    expect(
      await screen.findByRole("heading", { level: 1, name: "Nothing was connected" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("main")).toHaveTextContent(
      /no longer signed in as the person who asked/,
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe("answering no", () => {
  it("has the server forget the connection, and goes back to the security page", async () => {
    const { api, user, router } = open({ [`DELETE ${CONNECT}`]: () => null });

    await question();
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/account/security"));
    expect(api.calls(`DELETE ${CONNECT}`)).toHaveLength(1);
    expect(api.calls(`POST ${CONNECT}`)).toEqual([]);
  });

  it("goes back to the sign-in page for somebody who came with a password", async () => {
    const { api, user, router } = open({
      "GET /api/session": anonymous,
      // The sign-in page asks which ways in the server has.
      "GET /api/auth/methods": passwordOnly,
      [`GET ${CONNECT}`]: () => waiting({ kind: "sign_in" }),
      [`DELETE ${CONNECT}`]: () => null,
    });

    await question();
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    // With the form: another address of the page may have none.
    await waitFor(() => expect(router.state.location.href).toBe("/login?password=true"));
    expect(api.calls(`DELETE ${CONNECT}`)).toHaveLength(1);
  });
});

describe("with nothing waiting", () => {
  it("says that it took too long, and where to start again when signed in", async () => {
    open({ [`GET ${CONNECT}`]: () => apiFailure("not_found") });

    expect(
      await screen.findByRole("heading", { level: 1, name: "This took too long" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("main")).toHaveTextContent(
      /kept for ten minutes.*Nothing was connected/,
    );
    expect(screen.getByRole("link", { name: "Back to your sign-in methods" })).toHaveAttribute(
      "href",
      "/account/security",
    );
    expect(screen.queryByRole("button", { name: /Connect/ })).not.toBeInTheDocument();
    // On arrival focus stays where the browser put it.
    expect(screen.getByRole("heading", { level: 1 })).not.toHaveFocus();
  });

  it("leads somebody who is not signed in back to the sign-in page", async () => {
    open({ "GET /api/session": anonymous, [`GET ${CONNECT}`]: () => apiFailure("not_found") });

    await screen.findByRole("heading", { level: 1, name: "This took too long" });
    expect(screen.getByRole("link", { name: "Back to the sign-in page" })).toHaveAttribute(
      "href",
      "/login?password=true",
    );
  });

  it("says that the question is no longer open when another tab was asked a newer one", async () => {
    // The server knows only the newest question of a browser. A yes that names an older one
    // connects nothing, and is told so.
    const { api, user } = open({ [`POST ${CONNECT}`]: () => apiFailure("not_found") });

    await question();
    await user.click(screen.getByRole("button", { name: "Connect" }));

    const heading = await screen.findByRole("heading", {
      level: 1,
      name: "This question is no longer open",
    });
    expect(heading).toHaveFocus();
    expect(screen.getByRole("main")).toHaveTextContent(
      /you were asked a newer one in another tab, or this one waited longer than ten minutes/,
    );
    expect(screen.getByRole("main")).toHaveTextContent(/Nothing was connected from this page/);
    expect(screen.queryByRole("button", { name: "Connect" })).not.toBeInTheDocument();
    expect(api.calls(`POST ${CONNECT}`)).toEqual([
      { path: null, query: {}, body: { id: testId("ConnectionId", 1) } },
    ]);
  });

  it("can ask again when the server could not be reached", async () => {
    const { api, user } = open({ [`GET ${CONNECT}`]: () => apiFailure("unavailable") });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not load the connection that waits for your answer. Something went wrong on the server. Try again.",
    );
    api.mock({ [`GET ${CONNECT}`]: () => waiting() });
    expect(
      screen.getByRole("heading", { level: 1, name: "Connect your account" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Try again" }));

    expect(await question()).toBeInTheDocument();
  });
});
