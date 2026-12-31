import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { SessionInfo } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

const path = "/account/security";
const chrome =
  "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const firefox =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:146.0) Gecko/20100101 Firefox/146.0";

function aDevice(n: number, changes: Partial<SessionInfo> = {}): SessionInfo {
  return {
    id: testId("SessionId", n),
    device: "other",
    created_at: daysFromNow(-10),
    last_seen_at: daysFromNow(-2),
    ip: "192.0.2.7",
    user_agent: firefox,
    ...changes,
  };
}

const here = aDevice(1, { device: "this", user_agent: chrome, last_seen_at: daysFromNow(0) });
const laptop = aDevice(2);
const unknown = aDevice(3, { user_agent: null, ip: null });

function serve(more: MockHandlers = {}) {
  let devices = [here, laptop, unknown];
  const api = mockApi({
    "GET /api/session": () => signedIn(),
    "GET /api/me/sessions": () => listOf(devices),
    "GET /api/me/sign-in": () => ({ password: "set", providers: [] }),
    ...more,
  });
  return {
    api,
    change: (next: SessionInfo[]) => {
      devices = next;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

async function fillPassword(user: UserEvent, current: string, next: string) {
  await user.type(await screen.findByLabelText("Current password"), current);
  await user.type(screen.getByLabelText("New password"), next);
  await user.click(screen.getByRole("button", { name: "Change password" }));
}

describe("changing the password", () => {
  it("sends both passwords as typed, says what happened, and reloads the devices", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      "PUT /api/me/password": () => {
        change([here]);
        return null;
      },
    });
    renderApp(path);
    await row("Firefox on macOS");

    await fillPassword(user, " old secret ", "a much longer one");

    expect(
      await screen.findByText(
        "Password changed. Other sessions are signed out. API tokens and connected sign-ins stay: check the sign-ins below, and the tokens in each workspace's settings.",
      ),
    ).toBeInTheDocument();
    expect(api.calls("PUT /api/me/password")).toEqual([
      { path: null, query: {}, body: { current: " old secret ", new: "a much longer one" } },
    ]);
    // The other devices are gone from the list, without asking for it.
    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Firefox on macOS/ })).not.toBeInTheDocument(),
    );
    expect(screen.getByLabelText("Current password")).toHaveValue("");
    expect(screen.getByLabelText("New password")).toHaveValue("");
  });

  it("signs in with the new password when the answer with the new session got lost", async () => {
    const user = userEvent.setup();
    const { api } = serve({
      "PUT /api/me/password": () => apiFailure("already_done"),
      "POST /api/auth/login": () => aPerson(),
    });
    renderApp(path);
    await fillPassword(user, "old secret", "a much longer one");
    expect(await screen.findByText(/^Password changed\./)).toBeInTheDocument();
    expect(api.calls("POST /api/auth/login")).toMatchObject([
      { body: { email: "ana@example.org", password: "a much longer one", kind: "browser" } },
    ]);
  });

  it("says to sign in with the new password when that does not work", async () => {
    const user = userEvent.setup();
    serve({
      "PUT /api/me/password": () => apiFailure("already_done"),
      "POST /api/auth/login": () => apiFailure("unavailable"),
    });
    renderApp(path);
    await fillPassword(user, "old secret", "a much longer one");
    expect(await screen.findByText(/^Your password was changed, and/)).toHaveTextContent(
      "sign in with the new password.",
    );
    expect(document.body).not.toHaveTextContent("was not changed");
  });

  it("says that the password may have been changed when no answer came, and what to do, and never to try again", async () => {
    const user = userEvent.setup();
    serve({ "PUT /api/me/password": () => apiFailure("unavailable") });
    renderApp(path);
    await fillPassword(user, "old secret", "a much longer one");
    const said = await screen.findByText(/^We don't know if your password was changed\./);
    // Trying again with the old one would read as a wrong password, if it was changed.
    expect(said).toHaveTextContent(
      "We don't know if your password was changed. The server did not say. Try to sign in with the new one: if that works, it was changed.",
    );
    expect(document.body).not.toHaveTextContent(/try again/i);
    expect(document.body).not.toHaveTextContent("was not changed");
  });

  it("tells a password manager which field is which", async () => {
    serve();
    renderApp(path);
    expect(await screen.findByLabelText("Current password")).toHaveAttribute(
      "autocomplete",
      "current-password",
    );
    expect(screen.getByLabelText("New password")).toHaveAttribute("autocomplete", "new-password");
  });

  it("says at the field that the current password is wrong, and keeps both", async () => {
    const user = userEvent.setup();
    serve({ "PUT /api/me/password": () => apiFailure("invalid_credentials") });
    renderApp(path);

    await fillPassword(user, "not it", "a much longer one");

    expect(
      await screen.findByText("That is not your current password. Check it and try again."),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Current password")).toBeInvalid();
    expect(screen.getByLabelText("Current password")).toHaveValue("not it");
    expect(screen.getByLabelText("New password")).toHaveValue("a much longer one");
    expect(screen.queryByText(/Password changed/)).not.toBeInTheDocument();
  });

  it("says how long to wait after too many tries", async () => {
    const user = userEvent.setup();
    serve({ "PUT /api/me/password": () => apiFailure("rate_limited", { retryAfter: 90 }) });
    renderApp(path);

    await fillPassword(user, "not it", "a much longer one");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many attempts. Wait 90 seconds, then try again.",
    );
  });

  it("refuses a new password that is too short before asking the server", async () => {
    const user = userEvent.setup();
    const { api } = serve();
    renderApp(path);

    await fillPassword(user, "old secret", "short");

    // The rule stands under the field. The message says how far off this one is.
    expect(screen.getByText("At least 10 characters.")).toBeInTheDocument();
    expect(await screen.findByText("This one has 5.")).toBeInTheDocument();
    expect(screen.getByLabelText("New password")).toBeInvalid();
    expect(api.calls("PUT /api/me/password")).toEqual([]);
  });

  it("shows the server's word on the new password at that field", async () => {
    const user = userEvent.setup();
    serve({
      "PUT /api/me/password": () =>
        apiFailure("bad_request", { message: "password is too long", field: "new" }),
    });
    renderApp(path);

    await fillPassword(user, "old secret", "a much longer one");

    expect(await screen.findByText("Password is too long")).toBeInTheDocument();
    expect(screen.getByLabelText("New password")).toBeInvalid();
    expect(screen.getByLabelText("Current password")).toBeValid();
  });
});

describe("an account without a password", () => {
  it("is not asked to change one", async () => {
    serve({ "GET /api/me/sign-in": () => ({ password: "not_set", providers: [] }) });
    renderApp(path);
    await row("Chrome on Linux");
    expect(screen.queryByRole("heading", { name: "Password" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Current password")).not.toBeInTheDocument();
  });

  it("is offered the form when the server cannot say: most accounts have one", async () => {
    serve({ "GET /api/me/sign-in": () => apiFailure("unavailable") });
    renderApp(path);
    expect(await screen.findByLabelText("Current password")).toBeInTheDocument();
  });
});

describe("the devices", () => {
  it("lists every signed-in browser, and marks this one", async () => {
    serve();
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Devices signed in to your account" });
    expect(within(table).getAllByRole("row")).toHaveLength(4);

    const mine = await row("Chrome on Linux");
    expect(within(mine).getByText("This device")).toBeInTheDocument();
    expect(within(mine).queryByRole("button")).not.toBeInTheDocument();

    expect(await row("Firefox on macOS")).toHaveTextContent("192.0.2.7");
    expect(await row("An unknown browser")).toHaveTextContent("2 days ago");
  });

  it("signs one out, waits for the server, and reloads the list", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      "DELETE /api/me/sessions/{session_id}": () => {
        change([here, unknown]);
        return null;
      },
    });
    renderApp(path);

    await user.click(
      within(await row("Firefox on macOS")).getByRole("button", {
        name: "Sign out Firefox on macOS",
      }),
    );

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Firefox on macOS/ })).not.toBeInTheDocument(),
    );
    expect(api.calls("DELETE /api/me/sessions/{session_id}")).toEqual([
      { path: { session_id: laptop.id }, query: {}, body: null },
    ]);
    expect(api.calls("GET /api/me/sessions")).toHaveLength(2);
    expect(await row("An unknown browser")).toBeInTheDocument();
  });

  // Only the list is drawn again when a device goes, not the page around it.
  it("gives the focus to the device that moved up when the one that had it is gone", async () => {
    const user = userEvent.setup();
    const { change } = serve({
      "DELETE /api/me/sessions/{session_id}": () => {
        change([here, unknown]);
        return null;
      },
    });
    renderApp(path);

    const button = within(await row("Firefox on macOS")).getByRole("button");
    await user.click(button);

    await waitFor(() => expect(button).not.toBeInTheDocument());
    await waitFor(() =>
      expect(
        within(screen.getByRole("row", { name: /^An unknown browser/ })).getByRole("button"),
      ).toHaveFocus(),
    );
  });

  it("gives the focus to the heading, without scrolling to it, when no row can take it", async () => {
    const user = userEvent.setup();
    const { change } = serve({
      "DELETE /api/me/sessions/{session_id}": () => {
        change([here]);
        return null;
      },
    });
    change([here, laptop]);
    renderApp(path);
    const heading = await screen.findByRole("heading", { name: "Security" });
    const focus = vi.spyOn(heading, "focus");

    await user.click(within(await row("Firefox on macOS")).getByRole("button"));

    await waitFor(() => expect(heading).toHaveFocus());
    // Far down a long page, the list must not jump to its top.
    expect(focus).toHaveBeenCalledWith({ preventScroll: true });
  });

  it("signs all the others out at once", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      "DELETE /api/me/sessions": () => {
        change([here]);
        return null;
      },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Sign out all other devices" }));

    await waitFor(() => expect(screen.getAllByRole("row")).toHaveLength(2));
    expect(api.calls("DELETE /api/me/sessions")).toEqual([{ path: null, query: {}, body: null }]);
    expect(
      screen.queryByRole("button", { name: "Sign out all other devices" }),
    ).not.toBeInTheDocument();
  });

  // The row below moves up under the pointer when the device above it goes.
  it("does not take the second click of a double click for the next device", async () => {
    const user = userEvent.setup();
    const { api } = serve({ "DELETE /api/me/sessions/{session_id}": () => null });
    renderApp(path);

    const next = within(await row("An unknown browser")).getByRole("button", {
      name: "Sign out An unknown browser",
    });
    fireEvent.click(next, { detail: 2 });
    expect(api.calls("DELETE /api/me/sessions/{session_id}")).toEqual([]);

    await user.click(next);
    await waitFor(() => expect(api.calls("DELETE /api/me/sessions/{session_id}")).toHaveLength(1));
  });

  it("lets nothing else be signed out until the list is back", async () => {
    const user = userEvent.setup();
    serve({ "DELETE /api/me/sessions/{session_id}": () => new Promise(() => undefined) });
    renderApp(path);

    await user.click(
      within(await row("Firefox on macOS")).getByRole("button", {
        name: "Sign out Firefox on macOS",
      }),
    );

    const other = within(await row("An unknown browser")).getByRole("button");
    await waitFor(() => expect(other).toBeDisabled());
    expect(screen.getByRole("button", { name: "Sign out all other devices" })).toBeDisabled();
  });

  it("says nothing when the device was signed out already, and shows the list as it is", async () => {
    const user = userEvent.setup();
    const { change } = serve({
      "DELETE /api/me/sessions/{session_id}": () => {
        change([here, unknown]);
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await user.click(
      within(await row("Firefox on macOS")).getByRole("button", {
        name: "Sign out Firefox on macOS",
      }),
    );

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Firefox on macOS/ })).not.toBeInTheDocument(),
    );
    const toast = { name: "Mocked not_found", hidden: true };
    expect(screen.queryByRole("heading", toast)).not.toBeInTheDocument();
  });

  it("keeps a device listed when signing it out fails", async () => {
    const user = userEvent.setup();
    serve({ "DELETE /api/me/sessions/{session_id}": () => apiFailure("unavailable") });
    renderApp(path);

    await user.click(
      within(await row("Firefox on macOS")).getByRole("button", {
        name: "Sign out Firefox on macOS",
      }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "We don't know if Firefox on macOS was signed out. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    );
    const toast = { name: "Something went wrong on the server. Try again.", hidden: true };
    expect(screen.queryByRole("heading", toast)).not.toBeInTheDocument();
    expect(await row("Firefox on macOS")).toBeInTheDocument();
  });
});
