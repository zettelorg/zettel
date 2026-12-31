import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { PublicLink } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { aPublicLink } from "@/test/sharing";

import { ADDRESS, asked, L, open, plain, press } from "./links-testing";
import { P, page_id, workspace_id } from "./testing";

const RENEW = "Make a new address for the link without a name?";

describe("a link that somebody else has changed in the meantime", () => {
  it("leaves the moment at which a link ends as it is when only its name changes", async () => {
    let now = asked([press]);
    const { user, api, act, row } = await open(() => now, {
      [`PATCH ${L}`]: () => {
        const link = aPublicLink({ id: press.id, settings: { ...press.settings, name: "Radio" } });
        now = asked([link]);
        return { link };
      },
    });
    await row("Press");
    await act("the link “Press”", "Change…");
    const form = await screen.findByRole("dialog", { name: "Change the link “Press”" });
    const name = within(form).getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "Radio");
    await user.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(form).not.toBeInTheDocument());
    // Nothing is said of its end, nor of what it shows: a new name must not make a link last
    // longer, or shorter, whatever somebody else has decided about that by now.
    expect(api.calls(`PATCH ${L}`)[0]?.body).toEqual({ name: "Radio", expected_name: "Press" });
  });

  it("keeps what somebody else has narrowed when a name that was typed before is saved", async () => {
    const wide = { ...press, settings: { ...press.settings, shows: "page_and_below" } } as const;
    let now = asked([wide]);
    const { user, api, act, row, queryClient } = await open(() => now, {
      [`PATCH ${L}`]: () => ({ link: press }),
    });
    const change = async () => {
      await act("the link “Press”", "Change…");
      return within(await screen.findByRole("dialog", { name: "Change the link “Press”" }));
    };
    await row("Press");
    await user.type((await change()).getByLabelText("Name"), " office");
    await user.keyboard("{Escape}");
    // Ben lets the link show the page alone, while her name for it waits in the browser.
    now = asked([press]);
    await queryClient.invalidateQueries();
    await waitFor(async () => expect(await row("Press")).toHaveTextContent("Shows only this page"));
    const form = await change();
    expect(form.getByLabelText("Name")).toHaveValue("Press office");
    await user.click(form.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.calls(`PATCH ${L}`)).toHaveLength(1));
    const said = { name: "Press office", expected_name: "Press" };
    expect(api.calls(`PATCH ${L}`)[0]?.body).toEqual(said);
  });

  it("says so when somebody else has changed the same meanwhile, and keeps what was typed", async () => {
    const { user, act, row } = await open(() => asked([press]), {
      [`PATCH ${L}`]: () => apiFailure("value_changed"),
    });
    await row("Press");
    await act("the link “Press”", "Change…");
    const form = await screen.findByRole("dialog", { name: "Change the link “Press”" });
    await user.type(within(form).getByLabelText("Name"), " office");
    await user.click(within(form).getByRole("button", { name: "Save" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "Somebody else has changed the same of this link in the meantime.",
    );
    expect(within(form).getByLabelText("Name")).toHaveValue("Press office");
  });

  it("only keeps the link when nothing was changed in its form", async () => {
    const { user, api, act, row } = await open(() => asked([press]), {
      [`POST ${L}/keeper`]: () => press,
    });
    await row("Press");
    await act("the link “Press”", "Change…");
    const form = await screen.findByRole("dialog", { name: "Change the link “Press”" });
    await user.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(form).not.toBeInTheDocument());
    expect(api.calls(`POST ${L}/keeper`)).toHaveLength(1);
    expect(api.calls(`PATCH ${L}`)).toHaveLength(0);
  });

  it("says from the start that a day which was picked for a link is over by now", async () => {
    const { user, part } = await open(() => asked([]));
    const form = async () => {
      await user.click(within(part).getByRole("button", { name: "New link…" }));
      return within(await screen.findByRole("dialog", { name: "New public link" }));
    };
    const WHY = "A link cannot end on a day that is over.";
    const first = await form();
    // Nothing is wrong with a form that nobody has filled in.
    expect(first.queryByText(WHY)).not.toBeInTheDocument();
    // The days go by for a day that waits in the browser as they do for this one.
    await user.type(first.getByLabelText("Ends on"), "2001-01-01");
    await user.keyboard("{Escape}");
    const again = await form();
    expect(again.getByLabelText("Ends on")).toHaveValue("2001-01-01");
    expect(again.getByRole("button", { name: "Make link" })).toBeDisabled();
    expect(again.getByText(WHY)).toBeVisible();
    await user.click(again.getByRole("button", { name: "No end day" }));
    expect(again.queryByText(WHY)).not.toBeInTheDocument();
    expect(again.getByRole("button", { name: "Make link" })).toBeEnabled();
  });

  it("does not say that the old address works when the link has ended", async () => {
    const { user, act, row } = await open(() => asked([plain]), {
      [`POST ${L}/address`]: () => apiFailure("not_found"),
    });
    await row("No name");
    await act("the link without a name", "New address…");
    const question = await screen.findByRole("alertdialog", { name: RENEW });
    await user.click(within(question).getByRole("button", { name: "Make new address" }));
    const said = await within(question).findByRole("alert");
    expect(said).toHaveTextContent(
      "No new address was made. This link has ended in the meantime, or the page is no longer shared with you.",
    );
    expect(said).not.toHaveTextContent("still works");
  });

  it("does not say that the address works when the page went to the trash", async () => {
    const { user, act, row } = await open(() => asked([press, plain]), {
      [`DELETE ${L}`]: () => apiFailure("page_trashed"),
    });
    await row("Press");
    await act("the link “Press”", "End link…");
    const question = await screen.findByRole("alertdialog", {
      name: "End the link “Press” of “Plan”?",
    });
    await user.click(within(question).getByRole("button", { name: "End link" }));
    const said = await within(question).findByRole("alert");
    expect(said).toHaveTextContent(
      "You did not end the link “Press”. This page is in the trash, and a page in the trash has no public link.",
    );
    expect(said).not.toHaveTextContent("still works");
  });
});

describe("a list of links that could not be reloaded", () => {
  it("does not ask again what was answered while it was out of date", async () => {
    let fails = false;
    let answer = (): void => undefined;
    const made = new Promise<void>((resolve) => {
      answer = resolve;
    });
    const { user, api, part, row, act, queryClient } = await open(
      () => (fails ? apiFailure("unavailable") : asked([plain])),
      {
        [`POST ${L}/address`]: async () => {
          await made;
          return { link: plain, address: ADDRESS };
        },
      },
    );
    await row("No name");
    await act("the link without a name", "New address…");
    const question = await screen.findByRole("alertdialog", { name: RENEW });
    await user.click(within(question).getByRole("button", { name: "Make new address" }));
    await waitFor(() => expect(api.calls(`POST ${L}/address`)).toHaveLength(1));
    // The list is asked for every few seconds, and this time it does not come, while the yes is
    // still on its way.
    fails = true;
    await queryClient.invalidateQueries({ queryKey: keys.publicLink(workspace_id, page_id) });
    await waitFor(() => expect(part).toHaveTextContent("could not be reloaded"));

    // Then the answer arrives, and the list after it.
    fails = false;
    answer();
    const shown = await screen.findByRole("dialog", {
      name: "Copy the address of the public link",
    });
    await user.click(within(shown).getByRole("button", { name: "Done" }));
    await row("No name");
    // A second yes would end the address that was just given out.
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(api.calls(`POST ${L}/address`)).toHaveLength(1);
  });

  it("keeps the form that is open, with what was typed into it", async () => {
    let fails = false;
    const { user, part, queryClient } = await open(() =>
      fails ? apiFailure("unavailable") : asked([press]),
    );
    await user.click(await within(part).findByRole("button", { name: "New link…" }));
    const form = await screen.findByRole("dialog", { name: "New public link" });
    await user.type(within(form).getByLabelText("Name"), "Fair");
    fails = true;
    await queryClient.invalidateQueries({ queryKey: keys.publicLink(workspace_id, page_id) });
    await waitFor(() => expect(part).toHaveTextContent("could not be reloaded"));
    expect(form).toBeInTheDocument();
    expect(within(form).getByLabelText("Name")).toHaveValue("Fair");
  });
});

describe("a new link that the server has made before", () => {
  const already = () =>
    apiFailure("already_done", { made: { kind: "public_link", public_link_id: plain.id } });

  /** The form for a new link, whose request comes to `answers` one after the other. */
  async function making(...answers: (() => ReturnType<typeof apiFailure>)[]) {
    let listed: PublicLink[] = [];
    const opened = await open(() => asked(listed), {
      [`POST ${P}/public-links`]: () => {
        listed = [plain];
        return answers.shift()?.() ?? { link: plain, address: ADDRESS };
      },
      [`POST ${L}/address/read`]: () => ({ kind: "address", address: ADDRESS }),
    });
    const { user, part } = opened;
    const form = async () => {
      await user.click(within(part).getByRole("button", { name: "New link…" }));
      return within(await screen.findByRole("dialog", { name: "New public link" }));
    };
    return { ...opened, form };
  }
  const lost = (): never => {
    throw new TypeError("Failed to fetch");
  };

  it("is shown with its address, and no second one is made", async () => {
    const { user, api, form, row } = await making(lost, already);
    const first = await form();
    await user.click(first.getByRole("button", { name: "Make link" }));
    await first.findByText(/We don't know if the link was made/);
    await user.click(first.getByRole("button", { name: "Make link" }));
    expect(await screen.findByDisplayValue(ADDRESS)).toBeInTheDocument();
    expect(api.calls(`POST ${L}/address/read`)[0]?.path).toMatchObject({ link_id: plain.id });
    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(await row("No name")).toBeInTheDocument();
    expect(api.calls(`DELETE ${L}`)).toEqual([]);
    // The one that got lost, and the same once more.
    expect(api.calls(`POST ${P}/public-links`)).toHaveLength(2);
  });
});
