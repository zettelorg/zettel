import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AccountSignIn, ProviderGift } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

import { leaveForProvider } from "./leave";
import { SignInMethodsPanel } from "./sign-in-methods-panel";
import { accountSignIn, authorize, linked, renderAt } from "./testing";

vi.mock("./leave");
// The security page belongs to another feature. Here it is this panel and nothing else, inside
// the real app, so that what the app does about a refusal is part of the test.
vi.mock("@/features/account", () => ({ SecurityPage: () => <SignInMethodsPanel /> }));

const LIST = "GET /api/me/sign-in";
const START = "POST /api/auth/sso/{provider}/start";
const UNLINK = "DELETE /api/me/sign-in/{provider}";
const notLinked = { state: "not_linked" } as const;

beforeEach(() => {
  vi.mocked(leaveForProvider).mockReset();
});

function open(list: AccountSignIn, handlers: MockHandlers = {}, address = "/account/security") {
  const api = mockApi({ [LIST]: () => list, ...handlers });
  return { api, user: userEvent.setup(), ...renderAt(address, <SignInMethodsPanel />) };
}

const section = () => screen.findByRole("region", { name: "Sign-in methods" });
const row = async (name: string) => within(await section()).getByRole("listitem", { name });

describe("the ways into an account", () => {
  it("are not shown on a server without a provider", async () => {
    const { api, container } = open({ password: "set", providers: [] });
    await waitFor(() => expect(api.calls(LIST)).toHaveLength(1));
    await waitFor(() => expect(container.querySelector("[aria-busy]")).toBeNull());
    expect(container).toBeEmptyDOMElement();
  });

  it("list the password, and the provider that is not connected yet with the way to connect it", async () => {
    open(accountSignIn(notLinked));

    expect(await row("Password")).toHaveTextContent("A password is set.");
    const provider = await row("authentik");
    expect(provider).toHaveTextContent("Not connected.");
    expect(within(provider).getByRole("button", { name: "Connect authentik" })).toBeEnabled();
    expect(within(provider).queryByRole("button", { name: /Disconnect/ })).not.toBeInTheDocument();
  });

  it("say so when the account has no password", async () => {
    open(accountSignIn(linked({ disconnect: "only_way_in" }), "not_set"));
    expect(await row("Password")).toHaveTextContent("No password is set.");
  });

  it("show a connection by the address the provider knows the person by", async () => {
    open(accountSignIn(linked()));

    const provider = await row("authentik");
    expect(provider).toHaveTextContent("Connected");
    expect(provider).toHaveTextContent("ana@example.org");
    expect(provider).toHaveTextContent("Not used yet");
    expect(within(provider).getByRole("button", { name: "Disconnect authentik…" })).toBeEnabled();
    expect(within(provider).queryByRole("button", { name: /^Connect/ })).not.toBeInTheDocument();
  });

  it("show a connection without an address as well", async () => {
    open(accountSignIn(linked({ email: null })));
    expect(await row("authentik")).toHaveTextContent("Connected");
  });

  it.each([
    ["not_set", /only way into this account.*Set a password first/],
    ["set", /only way into this account.*only admins sign in with a password/],
  ] as const)(
    "refuse to disconnect the only way in, and say why when the password is %s",
    async (password, reason) => {
      open(accountSignIn(linked({ disconnect: "only_way_in" }), password));

      const provider = await row("authentik");
      const button = within(provider).getByRole("button", { name: "Disconnect authentik…" });
      expect(button).toHaveAttribute("aria-disabled", "true");
      expect(button).toHaveAccessibleDescription(reason);
      expect(provider).toHaveTextContent(reason);
    },
  );

  it("say what failed when somebody comes back from the provider without a connection", async () => {
    open(accountSignIn(notLinked), {}, "/account/security?sso=already_linked");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      /That authentik account is connected already, to this account or to another one here, so nothing changed\./,
    );
  });

  it("can be asked for again when the server did not answer", async () => {
    const { api, user } = open(accountSignIn(notLinked), { [LIST]: () => apiFailure("internal") });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Could not load your sign-in methods\./,
    );
    api.mock({ [LIST]: () => accountSignIn(notLinked) });
    await user.click(screen.getByRole("button", { name: "Try again" }));

    expect(await row("authentik")).toBeInTheDocument();
  });
});

describe("connecting", () => {
  it("asks the server for a trip to the provider that can only connect this account", async () => {
    const { api, user } = open(accountSignIn(notLinked), { [START]: () => ({ url: authorize }) });

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Connect authentik" }),
    );

    await waitFor(() => expect(leaveForProvider).toHaveBeenCalledOnce());
    expect(api.calls(START)).toEqual([
      { path: { provider: "oidc" }, query: {}, body: { purpose: "link" } },
    ]);
    expect(vi.mocked(leaveForProvider).mock.calls[0]?.[1]).toBe("assign");
  });

  it("says that the provider does not answer", async () => {
    const { user } = open(accountSignIn(notLinked), { [START]: () => apiFailure("unavailable") });

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Connect authentik" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(/authentik does not answer\./);
  });

  it("opens the sign-in dialog when the session is not fresh enough, and does not ask again by itself", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/session": () => signedIn(),
      // The dialog asks which ways in the server has.
      "GET /api/auth/methods": passwordOnly,
      [LIST]: () => accountSignIn(notLinked),
      [START]: () => apiFailure("reauthenticate"),
    });
    renderApp("/account/security");

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Connect authentik" }),
    );

    expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeInTheDocument();
    // Behind the dialog the page says what to do once it is closed.
    expect(
      await screen.findByText(/Sign in again first.*Then choose Connect once more/),
    ).toBeInTheDocument();
    expect(api.calls(START)).toHaveLength(1);
    expect(leaveForProvider).not.toHaveBeenCalled();
  });
});

describe("disconnecting", () => {
  it("asks first, tells the server which provider, and lists what is left", async () => {
    let list = accountSignIn(linked());
    const { api, user } = open(list, {
      [LIST]: () => list,
      [UNLINK]: () => {
        list = accountSignIn(notLinked);
        return null;
      },
    });

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Disconnect authentik…" }),
    );
    const dialog = await screen.findByRole("alertdialog", { name: "Disconnect authentik?" });
    expect(dialog).toHaveTextContent(
      /no longer get into this account through authentik \(ana@example.org\)/,
    );
    expect(dialog).toHaveTextContent(/signed out everywhere else/);
    expect(api.calls(UNLINK)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Disconnect" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(UNLINK)).toEqual([{ path: { provider: "oidc" }, query: {}, body: null }]);
    expect(await row("authentik")).toHaveTextContent("Not connected.");
    expect(api.calls(LIST)).toHaveLength(2);
  });

  it("says before what goes with the connection", async () => {
    const gifts: ProviderGift[] = [
      { workspace: "Family", loss: { what: "workspace" } },
      { workspace: "Work", loss: { what: "groups", names: ["Design", "Staff"] } },
      { workspace: "Club", loss: { what: "groups", names: [] } },
    ];
    const { user } = open(accountSignIn(linked({ gifts, is_server_admin: true })));
    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Disconnect authentik…" }),
    );
    const dialog = await screen.findByRole("alertdialog", { name: "Disconnect authentik?" });
    expect(dialog).toHaveTextContent(
      "You also lose what groups at authentik gave you: the workspace Family, your place in Design and Staff in the workspace Work, what is shared with a group of yours in the workspace Club, and the role of a server admin.",
    );
    expect(dialog).toHaveTextContent(/your private pages stay behind/);
  });

  it("names the workspace that needs another owner first", async () => {
    const gifts: ProviderGift[] = [
      { workspace: "Family", loss: { what: "last_owner" } },
      { workspace: "Work", loss: { what: "workspace" } },
    ];
    open(accountSignIn(linked({ disconnect: "last_owner", gifts })));
    const button = within(await row("authentik")).getByRole("button", {
      name: "Disconnect authentik…",
    });
    expect(button).toHaveAccessibleDescription(
      "You are the only owner of Family, and would leave it, because a group at authentik let you in. Make somebody else an owner there first.",
    );
  });

  it("changes nothing when the person thinks better of it", async () => {
    const { api, user } = open(accountSignIn(linked()), { [UNLINK]: () => null });

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Disconnect authentik…" }),
    );
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(UNLINK)).toEqual([]);
  });

  it("says in the question why the server refused, and keeps it open", async () => {
    const { api, user } = open(accountSignIn(linked()), { [UNLINK]: () => apiFailure("conflict") });

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Disconnect authentik…" }),
    );
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Disconnect" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      /only way into this account, so it stays connected/,
    );
    expect(api.calls(UNLINK)).toHaveLength(1);
    // The list is asked for again: it was out of date when it offered this.
    await waitFor(() => expect(api.calls(LIST)).toHaveLength(2));
  });

  it("opens the sign-in dialog when the session is not fresh enough, and sends nothing a second time", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/session": () => signedIn(),
      "GET /api/auth/methods": passwordOnly,
      [LIST]: () => accountSignIn(linked()),
      [UNLINK]: () => apiFailure("reauthenticate"),
    });
    renderApp("/account/security");

    await user.click(
      within(await row("authentik")).getByRole("button", { name: "Disconnect authentik…" }),
    );
    const question = await screen.findByRole("alertdialog");
    await user.click(within(question).getByRole("button", { name: "Disconnect" }));

    expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeInTheDocument();
    expect(
      await screen.findByText(/Sign in again first.*Then choose Disconnect once more/),
    ).toBeInTheDocument();
    expect(api.calls(UNLINK)).toHaveLength(1);
  });
});
