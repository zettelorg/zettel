import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import { apiFailure } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { aPublicLink } from "@/test/sharing";

import { today } from "./end-day";
import { ADDRESS, asked, fresh, L, open, plain, press, SECRET } from "./links-testing";
import { ShareButton } from "./ShareButton";
import {
  aPage,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  serveSharing,
  workspace_id,
} from "./testing";

/** How the button of a row is called that gives a link without a name a new address. */
const RENEW = "New address… for the link without a name";

describe("the public links of a page, for somebody with full access", () => {
  it("lists them as the server does, each with what it shows, until when and how it was used", async () => {
    const { part, row } = await open(() => asked([press, plain]));
    const items = await within(part).findAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent(/^Press/);
    expect(items[1]).toHaveTextContent(/^No name/);

    const first = await row("Press");
    expect(first).toHaveTextContent(/Shows only this page\. It ends on .+\./);
    expect(first).toHaveTextContent(/Made by Ana on .+\. Kept by Ben\./);
    expect(first).toHaveTextContent(/Opened 3 times, the last time/);
    const second = await row("No name");
    expect(second).toHaveTextContent(
      "Shows this page and the pages below it. It works until somebody ends it.",
    );
    expect(second).toHaveTextContent("Kept by you.");
    expect(second).toHaveTextContent("Never opened.");
    expect(within(second).queryByText("Its time is over")).not.toBeInTheDocument();
    expect(part).toHaveTextContent(
      "A link ends for good when whoever keeps it loses full access to this page.",
    );
  });

  it("says of a link whose time is over that it opens nothing any more", async () => {
    const over = aPublicLink({ settings: { ...fresh, name: "Fair", ends_at: daysFromNow(-1) } });
    const { row } = await open(() => asked([over]));
    const item = await row("Fair");
    expect(within(item).getByText("Its time is over")).toBeVisible();
    expect(item).toHaveTextContent(/It ended on .+, and opens nothing any more\./);
  });

  it("says of a link whose keeper was let go that it opens nothing for now", async () => {
    const { row } = await open(() =>
      asked([
        aPublicLink({ settings: { ...fresh, name: "Fair" }, standing: "rests" }),
        aPublicLink({
          id: testId("PublicLinkId", 2),
          settings: { ...fresh, name: "Old", ends_at: daysFromNow(-1) },
          standing: "rests",
        }),
      ]),
    );
    const item = await row("Fair");
    expect(within(item).getByText("It rests")).toBeVisible();
    expect(item).toHaveTextContent(/It works again when they are back, or when somebody else/);
    // One whose time is over does not come back.
    const old = await row("Old");
    expect(within(old).getByText("Its time is over")).toBeVisible();
    expect(old).not.toHaveTextContent(/It works again/);
  });

  it("makes a link with a name, and shows its address in a dialog that holds nobody back", async () => {
    let now = asked();
    const made = aPublicLink({ settings: { ...fresh, name: "Press" } });
    const { user, api, part, row, queryClient } = await open(() => now, {
      [`POST ${P}/public-links`]: () => {
        now = asked([made]);
        return { link: made, address: ADDRESS };
      },
    });
    expect(part).toHaveTextContent(
      "Anybody with the link can read this page. Pages below it that are restricted are not shown. This page has no link of its own.",
    );
    await user.click(within(part).getByRole("button", { name: "New link…" }));
    const form = await screen.findByRole("dialog", { name: "New public link" });
    await user.type(within(form).getByLabelText("Name"), "  Press ");
    await user.click(within(form).getByRole("button", { name: "Make link" }));

    const shown = await screen.findByRole("dialog", {
      name: "Copy the address of the public link",
    });
    expect(within(shown).getByLabelText("Address")).toHaveValue(ADDRESS);
    expect(shown).toHaveTextContent("You can copy it again from the list of links");
    expect(api.calls(`POST ${P}/public-links`)[0]?.body).toEqual({ ...fresh, name: "Press" });
    // The form has done its work: nothing but the address is in the way of the list.
    expect(screen.queryByRole("dialog", { name: "New public link" })).not.toBeInTheDocument();

    // It can be had again, so nothing is asked before it goes.
    await user.click(within(shown).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByDisplayValue(ADDRESS)).not.toBeInTheDocument());
    await row("Press");
    expect(document.body).not.toHaveTextContent(SECRET);
    const kept = JSON.stringify(
      [queryClient.getQueryCache().getAll(), queryClient.getMutationCache().getAll()].map((all) =>
        all.map(({ state }) => state.data),
      ),
    );
    expect(kept).not.toContain(SECRET);
  });

  it("says what the server says of a link too many, and offers none where there are twenty", async () => {
    const { user, part } = await open(() => asked(), {
      [`POST ${P}/public-links`]: () => apiFailure("conflict"),
    });
    await user.click(within(part).getByRole("button", { name: "New link…" }));
    const form = await screen.findByRole("dialog", { name: "New public link" });
    await user.click(within(form).getByRole("button", { name: "Make link" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "This page has 20 public links, and cannot have more. End one that is not needed any more.",
    );
    expect(screen.queryByLabelText("Address")).not.toBeInTheDocument();
  });

  it("offers no new link to a page that has twenty, and says why", async () => {
    const twenty = Array.from({ length: 20 }, (_, n) =>
      aPublicLink({ id: testId("PublicLinkId", n + 1) }),
    );
    const { part } = await open(() => asked(twenty));
    expect(await within(part).findAllByRole("listitem")).toHaveLength(20);
    expect(within(part).getByRole("button", { name: "New link…" })).toBeDisabled();
    expect(part).toHaveTextContent(
      "A page has at most 20 public links. End one that is not needed any more to make a new one.",
    );
  });

  it("asks the server for the address of a link, and keeps it nowhere", async () => {
    const { user, api, row, queryClient } = await open(() => asked([press, plain]), {
      [`POST ${L}/address/read`]: () => ({ kind: "address", address: ADDRESS }),
    });
    const item = await row("Press");
    await user.click(
      within(item).getByRole("button", { name: "Copy address of the link “Press”" }),
    );
    const shown = await screen.findByRole("dialog", {
      name: "Copy the address of the public link",
    });
    expect(within(shown).getByLabelText("Address")).toHaveValue(ADDRESS);
    expect(shown).toHaveTextContent(/Works until .+\./);
    expect(api.calls(`POST ${L}/address/read`)[0]?.path).toEqual({
      workspace_id,
      page_id,
      link_id: press.id,
    });
    await user.click(within(shown).getByRole("button", { name: "Done" }));
    const kept = JSON.stringify(
      [queryClient.getQueryCache().getAll(), queryClient.getMutationCache().getAll()].map((all) =>
        all.map(({ state }) => state.data),
      ),
    );
    expect(kept).not.toContain(SECRET);
  });

  it("says why a link from before addresses were kept cannot be copied, and gives it a new address", async () => {
    const old = aPublicLink({ address: "shown_once" });
    const { user, api, row } = await open(() => asked([old]), {
      [`POST ${L}/address`]: () => ({ link: aPublicLink(), address: ADDRESS }),
    });
    const item = await row("No name");
    expect(item).toHaveTextContent(
      "This link is from before this server kept the addresses of links, so its address cannot be copied here.",
    );
    expect(within(item).queryByRole("button", { name: /Copy address/ })).not.toBeInTheDocument();
    await user.click(within(item).getByRole("button", { name: RENEW }));
    const question = await screen.findByRole("alertdialog", {
      name: "Make a new address for the link without a name?",
    });
    expect(question).toHaveTextContent("The address you gave out before stops working at once");
    expect(api.calls(`POST ${L}/address`)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "Make new address" }));
    const shown = await screen.findByRole("dialog", {
      name: "Copy the address of the public link",
    });
    expect(within(shown).getByLabelText("Address")).toHaveValue(ADDRESS);
    expect(shown).toHaveTextContent("You can copy it again from the list of links");
  });

  it("says so when the server cannot read an address that it keeps", async () => {
    const { user, row } = await open(() => asked([plain]), {
      [`POST ${L}/address/read`]: () => ({ kind: "shown_once" }),
    });
    const item = await row("No name");
    await user.click(within(item).getByRole("button", { name: /Copy address/ }));
    await waitFor(() =>
      expect(item).toHaveTextContent("This server could not read the address that it keeps"),
    );
    expect(within(item).getByRole("button", { name: RENEW })).toBeVisible();
    expect(screen.queryByLabelText("Address")).not.toBeInTheDocument();
  });

  it("says where it was asked when the address is refused", async () => {
    const { user, part, row } = await open(() => asked([press]), {
      [`POST ${L}/address/read`]: () => apiFailure("forbidden"),
    });
    await user.click(within(await row("Press")).getByRole("button", { name: /Copy address/ }));
    expect(await within(part).findByRole("alert")).toHaveTextContent(
      "The address of the link “Press” was not shown. Public links were turned off in the meantime, or you no longer have full access to this page.",
    );
  });

  it("changes a link from its form, and whoever does keeps it", async () => {
    let now = asked([press]);
    const { user, api, act, row } = await open(() => now, {
      [`PATCH ${L}`]: () => {
        const link = aPublicLink({ id: press.id, settings: { ...fresh, name: "Press" } });
        now = asked([link]);
        return { link };
      },
    });
    await row("Press");
    await act("the link “Press”", "Change…");
    const form = await screen.findByRole("dialog", { name: "Change the link “Press”" });
    expect(form).toHaveTextContent("From now on you keep the link");
    expect(within(form).getByLabelText("Name")).toHaveValue("Press");
    await user.click(within(form).getByRole("button", { name: "No end day" }));
    await user.click(within(form).getByRole("combobox", { name: "Shows" }));
    await user.click(
      await screen.findByRole("option", { name: "This page and the pages below it" }),
    );
    await user.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(form).not.toBeInTheDocument());
    // Her name for it is what it was, so that is not said.
    expect(api.calls(`PATCH ${L}`)[0]?.body).toEqual({
      shows: "page_and_below",
      expected_shows: "page",
      ends_at: "never",
      expected_ends_at: press.settings.ends_at,
    });
    expect(api.calls(`PATCH ${L}`)[0]?.path).toMatchObject({ link_id: press.id });
    expect(await row("Press")).toHaveTextContent("Kept by you.");
  });

  it("sends no day that is over", async () => {
    const { user, api, act, row } = await open(() => asked([press]));
    await row("Press");
    await act("the link “Press”", "Change…");
    const form = await screen.findByRole("dialog", { name: "Change the link “Press”" });
    const day = within(form).getByLabelText("Ends on");
    expect(day).toHaveAttribute("min", today());
    await user.clear(day);
    await user.type(day, "2001-01-01");
    await user.tab();
    expect(await within(form).findByText("A link cannot end on a day that is over.")).toBeVisible();
    expect(within(form).getByRole("button", { name: "Save" })).toBeDisabled();
    expect(api.calls(`PATCH ${L}`)).toHaveLength(0);
  });

  it("lets somebody keep a link that another person keeps, and sends nothing about it", async () => {
    let now = asked([press]);
    // Somebody else has narrowed it since this row was read: the server answers with what it has.
    const mine = aPublicLink({ id: press.id, settings: { ...press.settings, name: "Press only" } });
    const { api, act, row } = await open(() => now, {
      [`POST ${L}/keeper`]: () => {
        now = asked([mine]);
        return mine;
      },
    });
    await row("Press");
    await act("the link “Press”", "Keep it yourself");
    await waitFor(async () => expect(await row("Press only")).toHaveTextContent("Kept by you."));
    // The request names the link and nothing else. What the row said of it a moment ago does not
    // go along, so it cannot undo what somebody decided meanwhile.
    const [sent, ...more] = api.calls(`POST ${L}/keeper`);
    expect(sent?.path).toMatchObject({ link_id: press.id });
    expect([sent?.body, sent?.query, more]).toEqual([null, {}, []]);
    expect(api.calls(`PATCH ${L}`)).toHaveLength(0);
  });

  it("ends one link after a question, and the others stay", async () => {
    let now = asked([press, plain]);
    const { user, api, part, act } = await open(() => now, {
      [`DELETE ${L}`]: () => {
        now = asked([plain]);
        return null;
      },
    });
    await within(part).findAllByRole("listitem");
    await act("the link “Press”", "End link…");
    const question = await screen.findByRole("alertdialog", {
      name: "End the link “Press” of “Plan”?",
    });
    expect(question).toHaveTextContent(
      "an ended link never works again, and a new link has a new address. The other links of this page go on working.",
    );
    // Nothing is sent before the answer.
    expect(api.calls(`DELETE ${L}`)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "End link" }));
    await waitFor(() => expect(within(part).getAllByRole("listitem")).toHaveLength(1));
    expect(api.calls(`DELETE ${L}`)[0]?.path).toMatchObject({ link_id: press.id });
    expect(within(part).queryByRole("button", { name: "End all links…" })).not.toBeInTheDocument();
    // The row went with the menu that asked: the keyboard stays in the list, and in the dialog.
    await waitFor(() =>
      expect(within(part).getByRole("button", { name: "New link…" })).toHaveFocus(),
    );
  });

  it("ends all links of the page after one question", async () => {
    let now = asked([press, plain]);
    const { user, api, part } = await open(() => now, {
      [`DELETE ${P}/public-links`]: () => {
        now = asked();
        return null;
      },
    });
    await user.click(await within(part).findByRole("button", { name: "End all links…" }));
    const question = await screen.findByRole("alertdialog", {
      name: "End all 2 public links of “Plan”?",
    });
    await user.click(within(question).getByRole("button", { name: "End all links" }));
    await waitFor(() => expect(within(part).queryByRole("listitem")).not.toBeInTheDocument());
    expect(api.calls(`DELETE ${P}/public-links`)).toHaveLength(1);
    await waitFor(() =>
      expect(within(part).getByRole("button", { name: "New link…" })).toHaveFocus(),
    );
  });

  it.each([
    ["off_in_workspace", "Public links are turned off in this workspace."],
    ["off_on_server", "Public links are turned off on this server."],
  ] as const)("offers nothing and says why when links are %s", async (allowed, why) => {
    const { part } = await open(() => asked([], { allowed }));
    expect(part).toHaveTextContent(why);
    expect(within(part).queryByRole("button", { name: "New link…" })).not.toBeInTheDocument();
  });

  it("says that a link of a page above shows this page too, and names no page that is hidden", async () => {
    const roadmap = { kind: "page", page_id: testId("PageId", 9), title: "Roadmap" } as const;
    const { part } = await open(() => asked([], { above: [roadmap, { kind: "hidden_page" }] }));
    expect(part).toHaveTextContent(
      "This page is public already: a link of “Roadmap”, and of 1 more above it shows it. A link of its own changes nothing about that, and ending one does not hide this page.",
    );
  });

  it("offers no change while it could not ask what is there now", async () => {
    let fails = false;
    const { part, row, queryClient } = await open(() =>
      fails ? apiFailure("unavailable") : asked([press]),
    );
    await row("Press");
    fails = true;
    await queryClient.invalidateQueries({ queryKey: keys.publicLink(workspace_id, page_id) });
    await waitFor(() =>
      expect(part).toHaveTextContent("The public links of this page could not be reloaded"),
    );
    expect(within(part).getByRole("button", { name: "New link…" })).toBeDisabled();
    expect(within(part).queryByRole("listitem")).not.toBeInTheDocument();
  });
});

describe("the public links of a page, for somebody without full access", () => {
  const reader = { ...inherited, mine: { level: "edit", source: { from: "here" } } } as const;

  async function openAs(isPublic: boolean) {
    const user = userEvent.setup();
    const { api } = serveSharing(reader, {}, aPage({ level: "edit", is_public: isPublic }));
    renderInWorkspace(<ShareButton page={page_id} isPublic={false} />);
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
    await within(dialog).findByRole("list", { name: "Who can open this page" });
    return { api, dialog };
  }

  it("says that the page is public, offers nothing, and does not ask for the links", async () => {
    const { api, dialog } = await openAs(true);
    expect(dialog).toHaveTextContent(
      "This page is public. Anybody with the link can read this page. Pages below it that are restricted are not shown. Only people with full access can end that.",
    );
    expect(within(dialog).queryByRole("button", { name: "New link…" })).not.toBeInTheDocument();
    expect(api.calls(`GET ${P}/public-links`)).toHaveLength(0);
  });

  it("says nothing of public links for a page that has none", async () => {
    const { dialog } = await openAs(false);
    expect(dialog).not.toHaveTextContent("public");
  });
});
