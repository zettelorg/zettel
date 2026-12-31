import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { SsoRulePreview, StoredSsoRule } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { daysFromNow, testId, testSlug } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { nothingElse, overview } from "./testing";

const RULES = "GET /api/admin/sso/rules";
const PREVIEW = "POST /api/admin/sso/rules/preview";
const SAVE = "POST /api/admin/sso/rules";

const family: StoredSsoRule = {
  id: testId("SsoRuleId", 1),
  rule: {
    gives: "workspace",
    rule: { group: "family", workspace: testSlug("home"), role: "member", effect: "follow" },
  },
  standing: "counts",
  made_by: "Ana",
  made_at: daysFromNow(-2),
};
const parents: StoredSsoRule = {
  id: testId("SsoRuleId", 2),
  rule: {
    gives: "group",
    rule: { group: "parents", workspace: testSlug("home"), fills: "Grown-ups" },
  },
  standing: "no_group",
  made_by: null,
  made_at: daysFromNow(-1),
};

function shows(changes: Partial<SsoRulePreview> = {}): SsoRulePreview {
  return {
    seen: "abc",
    place: "there",
    effects: [],
    effect_count: 0,
    people_count: 0,
    unknown: 0,
    ...changes,
  };
}

function open(rules: StoredSsoRule[] = [], preview = shows()) {
  let now = rules;
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/sso": () => overview(),
    ...nothingElse,
    [RULES]: () => listOf(now),
    [PREVIEW]: () => preview,
    [SAVE]: () => null,
  });
  renderApp("/admin/sso");
  return {
    api,
    user: userEvent.setup(),
    now: (next: StoredSsoRule[]) => {
      now = next;
    },
  };
}

const section = () => screen.findByRole("region", { name: "Rules set here" });
const press = async (user: ReturnType<typeof userEvent.setup>, name: string) =>
  user.click(await screen.findByRole("button", { name }));

/** Presses until that has sent `count` requests: two presses in one second are a double click. */
async function agree(
  user: ReturnType<typeof userEvent.setup>,
  name: string,
  sent: () => number,
  count = 1,
) {
  await waitFor(
    async () => {
      if (sent() < count) await user.click(screen.getByRole("button", { name }));
      expect(sent()).toBe(count);
    },
    { timeout: 4000, interval: 200 },
  );
}

async function pick(user: ReturnType<typeof userEvent.setup>, label: string, option: string) {
  await user.click(screen.getByRole("combobox", { name: label }));
  await user.click(await screen.findByRole("option", { name: option }));
}

async function ask(user: ReturnType<typeof userEvent.setup>, rule: string, item: string) {
  await press(user, `Actions for ${rule}`);
  await user.click(await screen.findByRole("menuitem", { name: item }));
  return screen.findByRole("dialog");
}

describe("the rules that are set in the browser", () => {
  it("are sentences, with who set them, and say why one does nothing", async () => {
    open([family, parents]);
    const rows = await within(await section()).findAllByRole("row", { name: /^Members of/ });
    expect(rows[0]).toHaveTextContent(
      /^Members of the group family join the workspace home as a member, for as long as they are in the group\./,
    );
    expect(rows[0]).toHaveTextContent(/Set by Ana on/);
    expect(rows[0]).not.toHaveTextContent("Does nothing");
    expect(rows[1]).toHaveTextContent(/in the group Grown-ups of the workspace home/);
    expect(rows[1]).toHaveTextContent("Does nothing The workspace has no group of this name.");
    expect(rows[1]).toHaveTextContent(/Set on/);
  });

  it("say so when there is none, and can be asked for again", async () => {
    const { api, user } = open();
    api.mock({ [RULES]: () => apiFailure("internal") });
    expect(await screen.findByText(/Could not load the rules\./)).toBeVisible();
    api.mock({ [RULES]: () => listOf([]) });
    await press(user, "Try again");
    expect(await within(await section()).findByText("No rule was set here.")).toBeVisible();
  });

  it("show what a new one does before it counts, those who lose something first", async () => {
    const { api, user, now } = open(
      [],
      shows({
        effects: [
          {
            user_id: testId("UserId", 2),
            display_name: "Ben",
            outcome: { what: "gets_role", from: "admin", to: "member" },
          },
          {
            user_id: testId("UserId", 3),
            display_name: "Cy",
            outcome: { what: "joins", role: "member" },
          },
        ],
        effect_count: 3,
        people_count: 2,
        unknown: 1,
      }),
    );
    await press(user, "New rule…");
    const dialog = await screen.findByRole("dialog", { name: "New rule" });
    expect(within(dialog).getByRole("button", { name: "Show what it does" })).toBeDisabled();
    const group = within(dialog).getByLabelText("Group at authentik");
    await user.click(group);
    // With a mark that nobody sees, from a page that somebody copied it from.
    await user.paste(" fam\u202eily ");
    await user.type(within(dialog).getByLabelText("Address of the workspace"), "home");
    await press(user, "Show what it does");

    const effect = await within(dialog).findByRole("region", { name: "What it does" });
    const [first, second] = within(effect).getAllByRole("listitem");
    expect(first).toHaveTextContent("Ben is a member from then on, and no longer an admin.");
    expect(second).toHaveTextContent("Cy joins the workspace as a member.");
    expect(effect).toHaveTextContent("It changes 3 things for 2 people:");
    expect(effect).toHaveTextContent("And 1 thing more.");
    expect(effect).toHaveTextContent(/It has named none yet for 1 person/);
    expect(api.calls(SAVE)).toHaveLength(0);

    now([family]);
    await press(user, "Set the rule");
    // A double click on the button before it is no yes.
    expect(api.calls(SAVE)).toHaveLength(0);
    await agree(user, "Set the rule", () => api.calls(SAVE).length);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    // It can have made a workspace, which the switcher has to know.
    expect(api.calls("GET /api/session").length).toBeGreaterThan(1);
    const edit = {
      edit: "add",
      rule: {
        gives: "workspace",
        group: "family",
        workspace: "home",
        role: "member",
        effect: "follow",
        make: null,
      },
    };
    expect(api.calls(PREVIEW).map(({ body }) => body)).toEqual([edit]);
    expect(api.calls(SAVE).map(({ body }) => body)).toEqual([{ edit, seen: "abc" }]);
    expect(await within(await section()).findByRole("row", { name: /^Members/ })).toBeVisible();
  });

  it("show it again as soon as something else is entered", async () => {
    const { user } = open([family]);
    const dialog = await ask(user, "the rule for family and home", "Change…");
    await press(user, "Show what it does");
    expect(await within(dialog).findByText(/Nobody gets or loses anything/)).toBeVisible();
    await pick(user, "Role", "Guest");
    expect(within(dialog).queryByRole("region")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Change the rule" })).toBeNull();
  });

  it("show nothing that was asked for before something else was entered", async () => {
    const { api, user } = open([family]);
    const answer = deferred();
    api.mock({ [PREVIEW]: () => answer.promise.then(() => shows()) });
    const dialog = await ask(user, "the rule for family and home", "Change…");
    await press(user, "Show what it does");
    await waitFor(() => expect(api.calls(PREVIEW)).toHaveLength(1));
    await pick(user, "Role", "Guest");
    answer.resolve();
    // The next one is about what is entered now, and is what is said yes to.
    api.mock({ [PREVIEW]: () => shows({ seen: "of a guest" }) });
    await agree(user, "Show what it does", () => api.calls(PREVIEW).length, 2);
    await within(dialog).findByRole("region", { name: "What it does" });
    await agree(user, "Change the rule", () => api.calls(SAVE).length);
    const edit = { edit: "change", rule_id: family.id, role: "guest", effect: "follow" };
    expect(api.calls(SAVE).map(({ body }) => body)).toEqual([{ edit, seen: "of a guest" }]);
  });

  it("say nothing about leaving where there is no group to leave", async () => {
    const group = "*";
    const rule = { group, workspace: testSlug("home"), role: "guest", effect: "add" } as const;
    open([{ ...family, rule: { gives: "workspace", rule } }]);
    const row = await within(await section()).findByRole("row", { name: /^Everyone/ });
    expect(row).not.toHaveTextContent(/Leaving the group/);
  });

  it("make a workspace with a new one, and say who owns it", async () => {
    const { api, user } = open([], shows({ place: "will_be_made" }));
    await press(user, "New rule…");
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Group at authentik"), "*");
    await user.type(within(dialog).getByLabelText("Address of the workspace"), "wiki");
    await pick(user, "Role", "Guest");
    await pick(
      user,
      "When somebody leaves the group",
      "They keep it: the rule only lets people in",
    );
    await user.type(within(dialog).getByLabelText("Make the workspace, with this name"), "Wiki");
    await press(user, "Show what it does");
    expect(await within(dialog).findByText(/you are its owner/)).toBeVisible();
    expect(api.calls(PREVIEW)[0]?.body).toEqual({
      edit: "add",
      rule: {
        gives: "workspace",
        group: "*",
        workspace: "wiki",
        role: "guest",
        effect: "add",
        make: "Wiki",
      },
    });
  });

  it("fill a group of a workspace", async () => {
    const { api, user } = open();
    await press(user, "New rule…");
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Group at authentik"), "parents");
    await pick(user, "Gives a place in", "A group of a workspace");
    await user.type(within(dialog).getByLabelText("Address of the workspace"), "home");
    await user.type(within(dialog).getByLabelText("Group in the workspace"), "Grown-ups");
    expect(within(dialog).queryByRole("combobox", { name: "Role" })).not.toBeInTheDocument();
    await press(user, "Show what it does");
    await within(dialog).findByRole("region", { name: "What it does" });
    expect(api.calls(PREVIEW)[0]?.body).toEqual({
      edit: "add",
      rule: { gives: "group", group: "parents", workspace: "home", fills: "Grown-ups" },
    });
  });

  it("send no address that cannot be one, and say so at its field", async () => {
    const { api, user } = open();
    await press(user, "New rule…");
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Group at authentik"), "family");
    await user.type(within(dialog).getByLabelText("Address of the workspace"), "Our home");
    await press(user, "Show what it does");
    const address = within(dialog).getByLabelText("Address of the workspace");
    expect(address).toHaveAccessibleDescription(/small letters, digits and single hyphens/);
    expect(api.calls(PREVIEW)).toHaveLength(0);
  });

  it("say why one cannot be, and why nothing was changed after all", async () => {
    const { api, user } = open([family]);
    const dialog = await ask(user, "the rule for family and home", "Remove…");
    expect(dialog).toHaveTextContent(/What the rule gave stays/);
    api.mock({ [PREVIEW]: () => apiFailure("not_found") });
    await press(user, "Show what it does");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/This rule is gone/);

    api.mock({ [PREVIEW]: () => shows(), [SAVE]: () => apiFailure("conflict") });
    await agree(user, "Show what it does", () => api.calls(PREVIEW).length, 2);
    await within(dialog).findByRole("region", { name: "What it does" });
    await agree(user, "Remove the rule", () => api.calls(SAVE).length);
    const alert = await within(dialog).findByText(/nothing was changed\. Look at it again/);
    expect(alert).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Show what it does" })).toBeVisible();
  });
});
