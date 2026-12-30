import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import type { ScimAccess, SsoOverview } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { nothingElse, overview, scim, settings, unlinked } from "./testing";

const SCIM = "GET /api/admin/sso/scim";
const SECRET = "POST /api/admin/sso/scim/secret";
const OFF = "DELETE /api/admin/sso/scim";
const HELD = "POST /api/admin/sso/scim/held";

const access = (changes: Partial<ScimAccess> = {}): ScimAccess => ({
  made_by: "Ana",
  made_at: daysFromNow(-2),
  last_used_at: daysFromNow(-1),
  is_replaced: false,
  people: 12,
  groups: 3,
  known: 10,
  unlisted: 0,
  held: [],
  held_seen: "none",
  held_count: 0,
  waiting: [],
  waiting_count: 0,
  silent: [],
  silent_count: 0,
  ...changes,
});

function newSecret() {
  const made = parseText("ScimSecret", "ab".repeat(32));
  if (made === null) throw new Error("the secret of the tests is malformed");
  return made;
}
const secret = newSecret();

function open(first: ScimAccess | null, sso: () => SsoOverview = overview) {
  let now = first;
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/sso": sso,
    ...nothingElse,
    [SCIM]: () => scim(now),
    [SECRET]: () => {
      now ??= access({ people: 0, groups: 0, known: 0, last_used_at: null });
      return { secret };
    },
    [OFF]: () => {
      now = null;
      return null;
    },
    [HELD]: () => null,
  });
  renderApp("/admin/sso");
  return {
    api,
    user: userEvent.setup(),
    now: (next: ScimAccess | null) => {
      now = next;
    },
  };
}

const section = () => screen.findByRole("region", { name: "People from authentik" });
const button = async (name: string) => within(await section()).findByRole("button", { name });

describe("what the provider sends by itself", () => {
  it("is off at first, and is turned on with a secret that is shown once", async () => {
    const { api, user } = open(null);
    expect(await within(await section()).findByText(/It is off\./)).toBeVisible();
    expect(within(await section()).getByLabelText("Address")).toHaveValue(
      "https://notes.example.org/api/scim/v2",
    );
    // What an admin decides with the next press.
    const [everybody, first] = within(await section()).getAllByRole("note");
    expect(everybody).toHaveTextContent(/^Everybody whom authentik sends gets an account/);
    expect(everybody).toHaveTextContent(/Without an invite, and also if/);
    expect(first).toHaveTextContent(/another email address than at authentik gets a second/);
    await user.click(await button("Turn on"));
    const dialog = await screen.findByRole("dialog", { name: "Copy the secret for the provider" });
    expect(within(dialog).getByLabelText("Secret")).toHaveValue(secret);
    // The page behind it is another one by now, and the secret is still there.
    await waitFor(() =>
      expect(screen.getByText(/authentik has not sent anybody yet/)).toBeInTheDocument(),
    );
    expect(within(dialog).getByLabelText("Secret")).toHaveValue(secret);
    expect(api.calls(SECRET).map(({ body }) => body)).toEqual([{ before: "ends_now" }]);
  });

  it("says what is on the list, and gets another secret without a gap", async () => {
    const { api, user } = open(access({ is_replaced: true }));
    const text = await section();
    expect(await within(text).findByText(/12 people and 3 groups on its list/)).toBeVisible();
    expect(text).toHaveTextContent(/The secret was made by Ana on/);
    expect(text).toHaveTextContent(/has not used it yet, so the one before it still works/);
    expect(within(text).queryByRole("note")).not.toBeInTheDocument();
    await user.click(await button("New secret…"));
    await user.click(await screen.findByRole("button", { name: "Make the secret" }));
    expect(await screen.findByLabelText("Secret")).toHaveValue(secret);
    expect(api.calls(SECRET).map(({ body }) => body)).toEqual([
      { before: "until_the_new_one_is_used" },
    ]);
  });

  it("lists whom the provider has not sent for long, and draws no conclusion", async () => {
    const silent: ScimAccess["silent"] = [
      {
        user_id: testId("UserId", 2),
        display_name: "Ben",
        last_sent_at: daysFromNow(-9),
        sent_since: 11,
      },
    ];
    const { user } = open(access({ silent, silent_count: 3 }));
    await user.click(
      await within(await section()).findByText("3 people were not sent for more than a day"),
    );
    const list = await screen.findByRole("list", { name: "Who was not sent for long" });
    expect(list).toHaveTextContent(/^Ben, last sent on .+\. 11 of 12 came since\.$/);
    expect(await section()).toHaveTextContent(/Nothing happens to them because of it/);
    expect(await section()).toHaveTextContent("These are the 1 who were not sent for longest.");
    expect(within(await section()).queryByRole("button", { name: /gone/ })).toBeNull();
  });

  it("says plainly that the list fits nobody, or not everybody", async () => {
    open(access({ known: 0, unlisted: 7 }));
    const note = await within(await section()).findByRole("note");
    expect(note).toHaveTextContent("The list fits nobody who has signed in here");
    expect(note).toHaveTextContent(/nothing that it says there does anything to 7 accounts/);
  });

  it("says how many accounts are not on it", async () => {
    open(access({ unlisted: 1 }));
    const note = await within(await section()).findByRole("note");
    expect(note).toHaveTextContent("1 account not on the list");
  });

  it("says who has no account, and why", async () => {
    open(
      access({
        waiting: [
          { user_name: "ben", name: "Ben", email: "ben@example.org", why: "connection" },
          { user_name: "cy", name: null, email: null, why: "address" },
          { user_name: "dee", name: "Dee", email: "dee@example.org", why: "disconnected" },
        ],
        waiting_count: 240,
      }),
    );
    const table = await within(await section()).findByRole("table");
    const note = within(await section()).getByRole("note");
    expect(note).toHaveTextContent("240 people on the list have no account here");
    expect(note).toHaveTextContent("These are the first 3.");
    expect(within(table).getByRole("row", { name: /^Dee/ })).toHaveTextContent(/get no second one/);
    expect(within(table).getByRole("row", { name: /^Ben/ })).toHaveTextContent(
      /An account here has this address/,
    );
    expect(within(table).getByRole("row", { name: /^cy/ })).toHaveTextContent(
      /no email address or no name/,
    );
  });

  it("holds a large sweep back until an admin has seen it", async () => {
    const held: ScimAccess["held"] = [
      {
        user_id: testId("UserId", 2),
        display_name: "Ben",
        account: "is_suspended",
        groups: ["cooks", "bakers"],
      },
      { user_id: testId("UserId", 3), display_name: "Cy", account: "stays", groups: ["cooks"] },
      { user_id: testId("UserId", 4), display_name: "Dee", account: "loses_sessions", groups: [] },
    ];
    const { api, user, now } = open(access({ held, held_count: 5, held_seen: "these" }));
    const list = await screen.findByRole("list", { name: "Who would lose what" });
    const [ben, cy, dee] = within(list).getAllByRole("listitem");
    expect(ben).toHaveTextContent(
      "Ben has their account suspended, and loses what rules gave for the groups cooks and bakers.",
    );
    expect(cy).toHaveTextContent("Cy loses what rules gave for the group cooks.");
    expect(dee).toHaveTextContent(/^Dee is the last admin of this server, and loses only/);
    expect(await section()).toHaveTextContent(/decide about these 3 first\. 2 people more are/);
    expect(await section()).toHaveTextContent(/Your answer is for all of them/);

    // The provider goes on meanwhile. What is behind the dialog now, they have not seen.
    api.mock({ [HELD]: () => apiFailure("conflict") });
    await user.click(await button("They have gone…"));
    const dialog = await screen.findByRole("alertdialog", { name: "Take it from 3 people?" });
    now(access({ held: held.slice(0, 1), held_count: 1, held_seen: "others" }));
    await user.click(within(dialog).getByRole("button", { name: "Take it from them" }));
    expect(await within(dialog).findByText(/nothing was changed/)).toBeVisible();
    await waitFor(() => expect(list).not.toHaveTextContent("Cy"));
    expect(dialog).toHaveAccessibleName("Take it from 3 people?");
    await user.click(within(dialog).getByRole("button", { name: "Take it from them" }));
    await waitFor(() => expect(api.calls(HELD)).toHaveLength(2));
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));

    api.mock({ [HELD]: () => null });
    await user.click(await button("It is a mistake…"));
    now(access());
    await user.click(await screen.findByRole("button", { name: "Let them keep it" }));
    await waitFor(() => expect(list).not.toBeInTheDocument());
    expect(api.calls(HELD).map(({ body }) => body)).toEqual([
      { decision: "apply", seen: "these" },
      { decision: "apply", seen: "these" },
      { decision: "keep", seen: "others" },
    ]);
  });

  it("is turned off after a question, and can be asked for again", async () => {
    const { api, user } = open(access());
    await user.click(await button("Turn off…"));
    const dialog = await screen.findByRole("alertdialog", { name: "Turn it off?" });
    expect(dialog).toHaveTextContent(/Accounts stay as they are/);
    await user.click(within(dialog).getByRole("button", { name: "Turn off" }));
    expect(await button("Turn on")).toBeVisible();
    expect(api.calls(OFF)).toHaveLength(1);
  });

  it("says so when it could not be loaded", async () => {
    const { api } = open(null);
    api.mock({ [SCIM]: () => apiFailure("internal") });
    expect(await screen.findByText(/Could not load what the provider sends/)).toBeVisible();
  });

  const onTheList =
    /^Whoever is on the list that authentik sends and has connected their account has it suspended/;

  // Ben has an account here with a password, and never connected it. He is in none of these numbers.
  it.each([0, 2])(
    "says for whom deactivating is enough and for whom not, with %i accounts not on the list",
    async (unlisted) => {
      open(access({ unlisted }));
      const leaving = await screen.findByRole("region", { name: "When somebody leaves" });
      expect(await within(leaving).findByText(onTheList)).toBeVisible();
      expect(within(leaving).getByRole("note")).toHaveTextContent(
        /^For whoever is not connected or not on the list, deactivating them in authentik is not enough.*does not stop their API tokens/,
      );
    },
  );

  // The list has made accounts that nobody has used. This server cannot ask about them, and need not.
  it.each([
    [null, /^For whoever is not connected, or is listed under “Changes at authentik” and not on/],
    [
      "it answered 503",
      /^Right now, for whoever is not connected or not on the list, deactivating/,
    ],
  ])("says the same for a server that asks as well (trouble: %s)", async (trouble, expected) => {
    const changes = {
      count: "within_minutes",
      people: 3,
      heard_at: null,
      trouble,
      others: [unlinked(2, "Ben")],
    } as const;
    const asks = () =>
      overview({ providers: [settings({ changes: { ...changes, others: [...changes.others] } })] });
    open(access(), asks);
    const leaving = await screen.findByRole("region", { name: "When somebody leaves" });
    expect(await within(leaving).findByText(onTheList)).toBeVisible();
    expect(within(leaving).getAllByRole("note")).toHaveLength(1);
    expect(within(leaving).getByRole("note")).toHaveTextContent(expected);
    expect(await screen.findByRole("region", { name: "Changes at authentik" })).toHaveTextContent(
      /That does not matter for whoever is on the list that authentik sends/,
    );
  });
});
