import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { aPublicLink } from "@/test/sharing";

import { asked, fresh, L, open, press } from "./links-testing";

describe("the columns and values of databases behind a link", () => {
  it("shows the values of databases only when somebody turns that on, and never for a page alone", async () => {
    const plain = aPublicLink({ id: press.id, settings: { ...fresh, name: "Press" } });
    const { user, api, act, row } = await open(() => asked([plain]), {
      [`PATCH ${L}`]: () => ({ link: plain }),
    });
    await row("Press");
    await act("the link “Press”", "Change…");
    const form = await screen.findByRole("dialog", { name: "Change the link “Press”" });
    const values = () => within(form).queryByRole("switch", { name: "Show columns and values" });
    expect(values()).not.toBeChecked();
    expect(form).toHaveTextContent(
      "Every column and value of the databases that the link shows becomes public, also hidden columns and those added later.",
    );
    const pages = within(form).getByRole("combobox", { name: "Shows" });
    await user.click(pages);
    await user.click(await screen.findByRole("option", { name: "Only this page" }));
    expect(values()).toBeNull();
    // Back again: it is off, whatever it was before.
    await user.click(pages);
    await user.click(
      await screen.findByRole("option", { name: "This page and the pages below it" }),
    );
    const off = values();
    if (off === null) throw new Error("There is no switch");
    expect(off).not.toBeChecked();
    await user.click(off);
    await user.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(form).not.toBeInTheDocument());
    expect(api.calls(`PATCH ${L}`)[0]?.body).toEqual({
      shows: "page_below_and_values",
      expected_shows: "page_and_below",
    });
  });
});
