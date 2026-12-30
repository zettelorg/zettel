import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { SsoOverview, SsoSettings } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { daysFromNow, testSlug } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { overview, settings, unlinked } from "./testing";

const OVERVIEW = "GET /api/admin/sso";

function open(answer: () => SsoOverview) {
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    [OVERVIEW]: answer,
  });
  return { api, user: userEvent.setup(), ...renderApp("/admin/sso") };
}

const region = (name: string | RegExp) => screen.findByRole("region", { name });
const rules = async () => within(await region("Rules")).getByRole("list");

describe("when a change at the provider counts", () => {
  const changesAt = (changes: SsoSettings["changes"]) =>
    open(() => overview({ providers: [settings({ changes })], password: "admins" }));

  it("is at the next sign-in for a server that does not ask again, which it could", async () => {
    changesAt({ count: "at_sign_in" });
    const section = await region("Changes at authentik");
    expect(section).toHaveTextContent(/looked at when they sign in through authentik, and not/);
    expect(section).toHaveTextContent("add offline_access to ZETTEL_OIDC_SCOPES");
  });

  it("is the same without a secret key, although somebody wanted it otherwise", async () => {
    changesAt({ count: "without_secret_key" });
    const section = await region("Changes at authentik");
    expect(within(section).getByRole("note")).toHaveTextContent("set ZETTEL_SECRET_KEY");
    expect(await region("When somebody leaves")).toHaveTextContent(/authentik is not enough/);
  });

  it("is within minutes for a server that asks again, and then deactivating somebody is enough", async () => {
    open(() =>
      overview({
        providers: [
          settings({
            admin_group: "admins",
            groups: [{ group: "parents", workspace: testSlug("home"), fills: "Grown-ups" }],
            workspaces: [
              { group: "family", workspace: testSlug("home"), role: "member", effect: "follow" },
              { group: "staff", workspace: testSlug("wiki"), role: "guest", effect: "add" },
            ],
            changes: {
              count: "within_minutes",
              people: 12,
              heard_at: daysFromNow(0),
              trouble: null,
              others: [],
            },
          }),
        ],
      }),
    );
    const section = await region("Changes at authentik");
    expect(section).toHaveTextContent(/asks authentik about 12 people every few minutes/);
    expect(section).toHaveTextContent(/It last heard something/);
    expect(within(section).queryByRole("note")).not.toBeInTheDocument();
    expect(within(section).queryByRole("table")).not.toBeInTheDocument();

    const leaving = await region("When somebody leaves");
    expect(leaving).toHaveTextContent(/^When somebody leavesDeactivate them in authentik\./);
    expect(leaving).toHaveTextContent(/their password and their API tokens/);
    expect(leaving).toHaveTextContent(/Only the last admin of this server keeps their account/);
    expect(leaving).toHaveTextContent(/Then look at the list under “Changes at authentik”/);
    expect(leaving).not.toHaveTextContent(/not enough/);

    const list = await rules();
    expect(list).toHaveTextContent(/looked at when somebody signs in, and every few minutes/);
    expect(list).not.toHaveTextContent(/not before/);
    expect(list).toHaveTextContent(/is an admin no more within minutes/);
    expect(list).toHaveTextContent(/removed only from the workspace joins again within minutes/);
  });

  it("says why the provider cannot be asked, and that nobody loses anything by it", async () => {
    changesAt({
      count: "within_minutes",
      people: 1,
      heard_at: null,
      trouble: "it answered 503",
      others: [],
    });
    const section = await region("Changes at authentik");
    expect(section).toHaveTextContent(/about 1 person every few minutes/);
    expect(section).not.toHaveTextContent(/It last heard/);
    const note = within(section).getByRole("note");
    expect(note).toHaveTextContent(/authentik cannot be asked right now/);
    expect(note).toHaveTextContent("This server says: it answered 503");
    expect(note).toHaveTextContent(/Nobody loses anything because of that/);
    const leaving = within(await region("When somebody leaves")).getByRole("note");
    expect(leaving).toHaveTextContent(/Right now, deactivating them in authentik is not enough/);
    expect(leaving).toHaveTextContent(/Disable their account here too/);
  });

  it("says that nobody can tell about the only one there is", async () => {
    changesAt({
      count: "within_minutes",
      people: 1,
      heard_at: daysFromNow(0),
      trouble: null,
      others: [],
    });
    const leaving = within(await region("When somebody leaves")).getByRole("note");
    expect(leaving).toHaveTextContent(/With only one person to ask about/);
    expect(leaving).not.toHaveTextContent(/whoever is listed/);
    expect(leaving).toHaveTextContent(/Disable their account here too/);
  });

  it("gives both reasons where there are both", async () => {
    changesAt({
      count: "within_minutes",
      people: 1,
      heard_at: daysFromNow(0),
      trouble: null,
      others: [unlinked(2, "Ben")],
    });
    const leaving = within(await region("When somebody leaves")).getByRole("note");
    expect(leaving).toHaveTextContent(/whoever is listed under “Changes at authentik”/);
    expect(leaving).toHaveTextContent(/With only one person to ask about/);
  });

  it("does not speak of only one person where there is none", async () => {
    changesAt({
      count: "within_minutes",
      people: 0,
      heard_at: null,
      trouble: null,
      others: [unlinked(2, "Ben")],
    });
    const leaving = within(await region("When somebody leaves")).getByRole("note");
    expect(leaving).toHaveTextContent(/whoever is listed under “Changes at authentik”/);
    expect(leaving).not.toHaveTextContent(/only one person/);
  });

  it("lists whom nobody can ask about, and says where to look if that is everybody", async () => {
    const others = [unlinked(2, "Ben"), unlinked(3, "Cy")];
    const { api, user } = changesAt({
      count: "within_minutes",
      people: 0,
      heard_at: null,
      trouble: null,
      others,
    });
    const section = await region("Changes at authentik");
    const note = within(section).getByRole("note");
    expect(note).toHaveTextContent(/cannot ask about anybody yet/);
    expect(note).toHaveTextContent(/the scope offline_access and the grant type “Refresh Token”/);
    expect(within(section).getByRole("row", { name: /Cy cy@home.example/ })).toBeInTheDocument();

    api.mock({
      [OVERVIEW]: () =>
        overview({
          providers: [
            settings({
              changes: {
                count: "within_minutes",
                people: 3,
                heard_at: daysFromNow(0),
                trouble: null,
                others: others.slice(1),
              },
            }),
          ],
        }),
    });
    await user.click(screen.getByRole("button", { name: "Check again" }));
    expect(await within(section).findByText(/cannot ask about 1 person/)).toBeInTheDocument();
    expect(section).toHaveTextContent(/They have to sign in through authentik once/);
    expect(section).not.toHaveTextContent(/grant type/);
    const leaving = within(await region("When somebody leaves")).getByRole("note");
    expect(leaving).toHaveTextContent(/whoever is listed under “Changes at authentik”/);
    expect(leaving).toHaveTextContent(/Disable their account here too/);
  });
});
