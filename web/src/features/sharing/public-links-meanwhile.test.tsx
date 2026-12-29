import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import { apiFailure } from "@/test/api-mock";
import { aPublicLink } from "@/test/sharing";

import { ADDRESS, asked, L, open, plain, press } from "./links-testing";
import { page_id, workspace_id } from "./testing";

const RENEW = "Make a new address for the link without a name?";

describe("a link that somebody else has changed in the meantime", () => {
  it("leaves the moment at which a link ends as it is when only its name changes", async () => {
    let now = asked([press]);
    const { user, api, act, row } = await open(() => now, {
      [`PUT ${L}`]: ({ body }) => {
        now = asked([aPublicLink({ id: press.id, settings: body })]);
        return aPublicLink({ id: press.id, settings: body });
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
    // Not the end of that day in this browser: the very moment that somebody chose, wherever
    // they were. A new name must not make a link last longer, or shorter.
    expect(api.calls(`PUT ${L}`)[0]?.body).toEqual({ ...press.settings, name: "Radio" });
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
