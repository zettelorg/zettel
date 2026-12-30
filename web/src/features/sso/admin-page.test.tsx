import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { SsoOverview } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testSlug } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { overview, settings, unlinked } from "./testing";

const OVERVIEW = "GET /api/admin/sso";

function open(answer: () => SsoOverview | ReturnType<typeof apiFailure>) {
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    [OVERVIEW]: answer,
    "GET /api/admin/sso/rules": () => [],
  });
  return { api, user: userEvent.setup(), ...renderApp("/admin/sso") };
}

const region = (name: string | RegExp) => screen.findByRole("region", { name });
const rules = async () => within(await region("Rules")).getByRole("list");

describe("the page about single sign-on", () => {
  it("is not there for somebody who is not an admin of the server", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    renderApp("/admin/sso");
    expect(await screen.findByRole("heading", { level: 1, name: "Not found" })).toBeInTheDocument();
  });

  it("says how to set a provider up on a server that has none", async () => {
    open(() => overview({ providers: [] }));

    expect(
      await screen.findByRole("heading", { level: 1, name: "Single sign-on" }),
    ).toBeInTheDocument();
    const main = await screen.findByText("Single sign-on is not set up");
    expect(main.parentElement).toHaveTextContent(/People sign in to this server with a password/);
    expect(main.parentElement).toHaveTextContent("ZETTEL_OIDC_ISSUER");
    expect(screen.queryByRole("region", { name: "Rules" })).not.toBeInTheDocument();
    expect(screen.queryByText(/Deactivating someone/)).not.toBeInTheDocument();
  });

  it("can ask again when the server did not answer", async () => {
    const { api, user } = open(() => apiFailure("internal"));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      /Could not load the single sign-on settings\./,
    );
    api.mock({ [OVERVIEW]: () => overview() });
    await user.click(screen.getByRole("button", { name: "Try again" }));

    expect(await region("authentik")).toBeInTheDocument();
  });
});

describe("whether the provider works", () => {
  it("says that it answers, who it is, and what this does not show", async () => {
    open(() => overview());

    const provider = await region("authentik");
    expect(provider).toHaveTextContent("Answers");
    expect(provider).not.toHaveTextContent("Working");
    expect(provider).toHaveTextContent(
      /This server reached authentik just now and read its settings and signing keys\./,
    );
    // Only a sign-in sends the secret, so only a sign-in shows whether it is right.
    expect(provider).toHaveTextContent(
      /The client secret was not tried: only a sign-in does that\./,
    );
    expect(provider).toHaveTextContent("https://sso.example.org/application/o/zettel/");
    expect(provider).toHaveTextContent("zettel");
  });

  it("gives the server's reason when it does not, and says what still works", async () => {
    open(() =>
      overview({
        providers: [
          settings({
            check: { state: "failing", reason: "choose a signing key for this provider" },
          }),
        ],
      }),
    );

    const provider = await region("authentik");
    expect(provider).toHaveTextContent("Not working");
    expect(provider).toHaveTextContent(/Nobody can sign in through authentik right now/);
    expect(provider).toHaveTextContent("choose a signing key for this provider");
    expect(provider).toHaveTextContent(/stay signed in, and passwords work as before/);
    expect(provider).not.toHaveTextContent(/reached authentik just now/);
  });

  it("says so when asking again fails, and that what it shows is from before", async () => {
    const { api, user } = open(() => overview());
    const check = within(await region("authentik")).getByRole("button", { name: "Check again" });

    api.mock({ [OVERVIEW]: () => apiFailure("unavailable") });
    await user.click(check);

    const provider = await region("authentik");
    expect(await within(provider).findByRole("alert")).toHaveTextContent(
      "Could not ask again. Something went wrong on the server. Try again. What this page shows is from the last time it worked.",
    );
    expect(provider).toHaveTextContent("Answers");

    api.mock({ [OVERVIEW]: () => overview() });
    await user.click(check);
    await waitFor(() => expect(within(provider).queryByRole("alert")).not.toBeInTheDocument());
  });

  it("asks the provider again on request", async () => {
    let check: SsoOverview["providers"][number]["check"] = {
      state: "failing",
      reason: "timed out",
    };
    const { api, user } = open(() => overview({ providers: [settings({ check })] }));

    await user.click(
      within(await region("authentik")).getByRole("button", { name: "Check again" }),
    );
    check = { state: "working" };
    await user.click(
      within(await region("authentik")).getByRole("button", { name: "Check again" }),
    );

    expect(await within(await region("authentik")).findByText("Answers")).toBeInTheDocument();
    expect(api.calls(OVERVIEW).length).toBeGreaterThanOrEqual(3);
  });

  it("offers the two addresses the provider has to be given, each to copy", async () => {
    open(() => overview());

    const addresses = await region("Addresses for authentik");
    expect(within(addresses).getByLabelText("Redirect URI")).toHaveValue(
      "https://notes.example.org/api/auth/sso/oidc/callback",
    );
    expect(within(addresses).getByLabelText("Back-channel logout URI")).toHaveValue(
      "https://notes.example.org/api/auth/sso/oidc/logout",
    );
    expect(
      within(addresses)
        .getAllByRole("button", { name: /^Copy / })
        .map((button) => button.textContent),
    ).toEqual(["Copy Redirect URI", "Copy Back-channel logout URI"]);
  });
});

describe("the rules, in words", () => {
  it("are those of a server as it is first set up", async () => {
    open(() => overview());

    const list = await rules();
    expect(list).toHaveTextContent(/Only people with an invite get an account\./);
    expect(list).toHaveTextContent(/Everyone who has a password can sign in with it/);
    expect(list).toHaveTextContent(/No group at authentik makes anyone an admin of this server\./);
    expect(list).toHaveTextContent(
      /These settings let nobody into a workspace because of a group at authentik\./,
    );
    expect(list).toHaveTextContent(/ends after 7 days/);
    expect(list).toHaveTextContent("/login?password");
  });

  it("say who gets an account without an invite", async () => {
    open(() => overview({ providers: [settings({ new_accounts: "anyone" })] }));
    expect(await rules()).toHaveTextContent(
      /Everyone who can sign in through authentik gets an account here the first time they do\./,
    );
  });

  it("say when passwords are for admins only", async () => {
    open(() => overview({ password: "admins" }));
    expect(await rules()).toHaveTextContent(
      /Only admins of this server can sign in with a password\. Everyone else has to use authentik\. The sign-in page does not show the password form: admins open \/login\?password for it\./,
    );
  });

  it("name the group that makes admins, where that counts, and how long leaving it takes", async () => {
    open(() => overview({ providers: [settings({ admin_group: "zettel-admins" })] }));
    const list = await rules();
    expect(list).toHaveTextContent(
      /Members of the group zettel-admins are admins of this server while they are signed in through authentik\./,
    );
    expect(list).toHaveTextContent(
      /Somebody taken out of the group stays an admin in a session that is open, until they next sign in through authentik: 7 days at most\./,
    );
    expect(list).toHaveTextContent(/To end it at once, also remove their admin role under Users\./);
  });

  it("say who joins which workspace, and what leaving a group does", async () => {
    open(() =>
      overview({
        providers: [
          settings({
            workspaces: [
              {
                group: "family",
                workspace: testSlug("smith-family"),
                role: "member",
                effect: "add",
              },
              { group: "*", workspace: testSlug("wiki"), role: "guest", effect: "follow" },
              { group: "ops", workspace: testSlug("infra"), role: "admin", effect: "follow" },
            ],
          }),
        ],
      }),
    );

    const list = await rules();
    expect(list).toHaveTextContent(
      /Members of the group family join the workspace smith-family as a member\./,
    );
    expect(list).toHaveTextContent(
      /Everyone who signs in through authentik joins the workspace wiki as a guest, and has the role of this rule from then on\./,
    );
    expect(list).toHaveTextContent(
      /Members of the group ops join the workspace infra as an admin, for as long as they are in the group\./,
    );
    expect(list).toHaveTextContent(
      "ZETTEL_OIDC_WORKSPACES=family=smith-family:member, *=wiki:guest:follow, ops=infra:admin:follow",
    );
    expect(list).toHaveTextContent(/Whoever is in the group no more loses what the rule gave them/);
    expect(list).toHaveTextContent(/unless authentik names no group of theirs at all/);
    expect(list).toHaveTextContent(/A rule without :follow removes nobody/);
    expect(list).toHaveTextContent(
      /somebody removed only from the workspace joins again at their next sign-in/,
    );
    expect(list).toHaveTextContent(/take them out of both/);
    expect(list).not.toHaveTextContent(/adds anyone to a workspace/);
  });

  it("say which groups fill which, and only if there are any", async () => {
    const [parents, all] = [
      { group: "parents", workspace: testSlug("smith-family"), fills: "Grown-ups" },
      { group: "*", workspace: testSlug("wiki"), fills: "Readers" },
    ];
    open(() => overview({ providers: [settings({ groups: [parents, all] })] }));
    const list = await rules();
    expect(list).toHaveTextContent(
      /Members of the group parents are in the group Grown-ups of the workspace smith-family, if they are in the workspace\./,
    );
    expect(list).toHaveTextContent(
      /Every member who signs in through authentik is in the group Readers of the workspace wiki\./,
    );
    expect(list).toHaveTextContent(
      "ZETTEL_OIDC_GROUPS=parents=smith-family:Grown-ups, *=wiki:Readers",
    );
    expect(list).toHaveTextContent(/Whoever was in the group before the rule stays/);
  });

  it("count a single day as one", async () => {
    open(() => overview({ providers: [settings({ session_days: 1 })] }));
    expect(await rules()).toHaveTextContent(/ends after 1 day\./);
  });
});

describe("accounts without a connection", () => {
  const title = "Accounts without a connection";

  it("are none when everybody has connected", async () => {
    open(() => overview());
    const section = await region(title);
    expect(section).toHaveTextContent(/Everyone who signs in here has connected authentik/);
    expect(within(section).queryByRole("table")).not.toBeInTheDocument();
  });

  it("are listed, without alarm, while passwords work for everyone", async () => {
    open(() => overview({ unlinked: [unlinked(2, "Ben")] }));

    const section = await region(title);
    expect(section).toHaveTextContent(/1 person signs in with a password only/);
    expect(within(section).getByRole("row", { name: /Ben ben@home.example/ })).toBeInTheDocument();
    expect(section).not.toHaveTextContent(/cannot sign in/);
  });

  it("are a warning where passwords are for admins: these people are stopped at the door", async () => {
    open(() =>
      overview({
        password: "admins",
        unlinked: [unlinked(2, "Ben"), unlinked(3, "Cy"), unlinked(4, "Dee")],
      }),
    );

    const section = await region(title);
    expect(within(section).getByRole("note")).toHaveTextContent(
      /3 people cannot sign in until they connect authentik\./,
    );
    expect(within(section).getByRole("note")).toHaveTextContent(
      /Tell them to continue with authentik.*asks for their password once.*\/login\?password/,
    );
    expect(within(section).getAllByRole("row")).toHaveLength(4);
    expect(within(section).getByRole("row", { name: /Dee dee@home.example/ })).toBeInTheDocument();
  });

  it("speak of one person as one", async () => {
    open(() => overview({ password: "admins", unlinked: [unlinked(2, "Ben")] }));
    expect(within(await region(title)).getByRole("note")).toHaveTextContent(
      /1 person cannot sign in until they connect authentik\./,
    );
  });
});

describe("what deactivating somebody at the provider does not do", () => {
  it("is said plainly: passwords and API tokens go on, so disable the account here too", async () => {
    open(() => overview());

    const section = await region("When somebody leaves");
    const note = within(section).getByRole("note");
    expect(note).toHaveTextContent(
      "Deactivating someone in authentik ends the sessions they began there, within seconds. It does not end sessions that began with a password, it does not stop them signing in with a password, and it does not stop their API tokens. Disable their account here too: that ends all of it.",
    );
    expect(
      within(section).getByRole("link", { name: "Disable an account under Users" }),
    ).toHaveAttribute("href", "/admin/users");
  });

  it("is said for a server where passwords are for admins: tokens go on, and so do admins", async () => {
    open(() => overview({ password: "admins" }));

    const note = within(await region("When somebody leaves")).getByRole("note");
    expect(note).toHaveTextContent(/It does not stop their API tokens/);
    expect(note).toHaveTextContent(/an admin of this server can still sign in with a password/);
    expect(note).toHaveTextContent(/Disable their account here too/);
  });
});
