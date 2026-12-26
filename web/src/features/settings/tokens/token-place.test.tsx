import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aSpace } from "@/test/pages";
import { renderApp } from "@/test/render-app";

import {
  backup,
  chooseWhere,
  EVERYWHERE,
  openForm,
  path,
  recipes,
  secret,
  serve,
  W,
} from "./tokens-setup";

const made = { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) };
const WHERE = { name: "Where may it go?" };

async function named(user: UserEvent) {
  const form = await openForm(user);
  await user.type(within(form).getByLabelText("Name"), "Importer");
  return form;
}

async function scope(user: UserEvent, form: HTMLElement, name: string) {
  await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
  await user.click(await screen.findByRole("option", { name }));
}

describe("where a new token may go", () => {
  it("offers the person's spaces first, each with who reads it, and then the whole workspace", async () => {
    const user = userEvent.setup();
    serve("member");
    renderApp(path);
    const form = await named(user);

    await user.click(within(form).getByRole("combobox", WHERE));
    const options = within(await screen.findByRole("listbox")).getAllByRole("option");
    expect(options.map((option) => option.textContent)).toEqual([
      "Recipes · read by 5 people, 1 of them a guest",
      // The person's own private space, as it is called everywhere.
      "Private · read by you alone",
      "The whole workspace",
    ]);
  });

  it("is not chosen for the person, and has to be before the token can be made", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const form = await named(user);

    expect(within(form).getByRole("combobox", WHERE)).toHaveTextContent(
      "Choose a space, or the whole workspace",
    );
    expect(within(form).getByRole("button", { name: "Create token" })).toBeDisabled();
    // The form starts with a token that only reads, and says nothing of writing.
    expect(form).toHaveTextContent(
      "In one space a program reads that space only, without its restricted pages. That is enough for most.",
    );
    expect(form).not.toHaveTextContent("writes");
    await scope(user, form, "Read and write");
    expect(form).toHaveTextContent("In one space a program sees and writes that space only");
  });

  // "Claude may read my recipes and nothing else" is no token that writes.
  it("says of a token that only reads that it reads, in a space and everywhere", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const form = await named(user);

    await chooseWhere(user, form, /^Recipes/);
    expect(form).toHaveTextContent(
      "It reads this space only, without its restricted pages. It changes nothing.",
    );
    await chooseWhere(user, form, EVERYWHERE);
    expect(form).toHaveTextContent("It reads whatever you can read, and changes nothing.");
    expect(form).not.toHaveTextContent("writes");
  });

  it("does not promise writing in a space where the person can only read", async () => {
    const user = userEvent.setup();
    const album = aSpace(3, { name: "Album", level: "view" });
    serve("member", { ...made, [`GET ${W}/spaces`]: () => [recipes, album] });
    renderApp(path);
    const form = await named(user);
    await scope(user, form, "Read and write");

    await chooseWhere(user, form, /^Album/);
    expect(form).toHaveTextContent(
      "It reads this space only, without its restricted pages. You cannot change pages in this space yourself, so a program cannot with your token either, whatever the token may do.",
    );
  });

  it("sends the space, and says who reads what a program writes there", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", made);
    renderApp(path);
    const form = await named(user);
    await scope(user, form, "Read and write");

    await chooseWhere(user, form, /^Recipes/);
    expect(form).toHaveTextContent(
      "It sees and writes this space only, without its restricted pages. What it writes there is read by 5 people, 1 of them a guest. Pages there that somebody from outside the space was invited to are read, and not changed.",
    );
    // Nothing to ask about AI assistants: in one space they write as the token may.
    expect(within(form).queryByRole("checkbox")).not.toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(api.calls(`POST ${W}/tokens`)[0]?.body).toEqual({
      name: "Importer",
      scope: "write",
      reach: { kind: "space", space_id: recipes.id },
      lifetime: "quarter",
    });
  });

  it("leaves a token that shares or administers the whole workspace only, and says why", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", made);
    renderApp(path);
    const form = await named(user);
    // A space was chosen before the scope was.
    await chooseWhere(user, form, /^Recipes/);
    await scope(user, form, "Read, write, share and delete");

    const where = within(form).getByRole("combobox", WHERE);
    expect(where).toHaveTextContent(EVERYWHERE);
    expect(where).toBeDisabled();
    expect(form).toHaveTextContent(
      "A token that shares, deletes for good or administers is for the whole workspace: sharing changes who reads the pages of a space.",
    );
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(api.calls(`POST ${W}/tokens`)[0]?.body).toMatchObject({
      scope: "full",
      reach: { kind: "workspace", mcp: "refused" },
    });
  });

  it("goes back to the space that was chosen when the scope fits one again", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const form = await named(user);
    await chooseWhere(user, form, /^Recipes/);
    await scope(user, form, "Read, write, share and delete");
    await scope(user, form, "Read only");
    expect(within(form).getByRole("combobox", WHERE)).toHaveTextContent(/^Recipes/);
  });

  // A failure must never leave the widest place as the only one to choose.
  it("offers no place at all when the spaces cannot be loaded, says so, and loads them when asked", async () => {
    const user = userEvent.setup();
    let fails = true;
    const { api } = serve("member", {
      ...made,
      [`GET ${W}/spaces`]: () => (fails ? apiFailure("unavailable") : [recipes]),
    });
    renderApp(path);
    const form = await named(user);

    const where = within(form).getByRole("combobox", WHERE);
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "Your spaces could not be loaded, so there is no place to choose yet.",
    );
    expect(where).toBeDisabled();
    expect(where).toHaveTextContent("Your spaces are not known");
    expect(
      screen.queryByRole("option", { name: EVERYWHERE, hidden: true }),
    ).not.toBeInTheDocument();
    expect(within(form).getByRole("button", { name: "Create token" })).toBeDisabled();

    fails = false;
    await user.click(within(form).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(where).toBeEnabled());
    expect(within(form).queryByRole("alert")).not.toBeInTheDocument();
    await chooseWhere(user, form, /^Recipes/);
    await user.click(within(form).getByRole("button", { name: "Create token" }));
    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(api.calls(`POST ${W}/tokens`)[0]?.body).toMatchObject({
      reach: { kind: "space", space_id: recipes.id },
    });
  });

  it("offers nothing while the spaces are on their way", async () => {
    const user = userEvent.setup();
    const spaces = deferred();
    serve("member", {
      [`GET ${W}/spaces`]: async () => {
        await spaces.promise;
        return [recipes];
      },
    });
    renderApp(path);
    const form = await named(user);

    const where = within(form).getByRole("combobox", WHERE);
    expect(where).toBeDisabled();
    expect(where).toHaveTextContent("Loading your spaces…");
    expect(within(form).queryByRole("alert")).not.toBeInTheDocument();
    spaces.resolve();
    await waitFor(() => expect(where).toBeEnabled());
    expect(where).toHaveTextContent("Choose a space, or the whole workspace");
  });

  // Such a token is for the whole workspace whatever the spaces are, so it needs none of them.
  it("still makes a token that shares when the spaces cannot be loaded", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", {
      ...made,
      [`GET ${W}/spaces`]: () => apiFailure("unavailable"),
    });
    renderApp(path);
    const form = await named(user);
    await scope(user, form, "Read, write, share and delete");

    expect(within(form).getByRole("combobox", WHERE)).toHaveTextContent(EVERYWHERE);
    expect(within(form).queryByRole("button", { name: "Try again" })).not.toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Create token" }));
    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(api.calls(`POST ${W}/tokens`)[0]?.body).toMatchObject({ scope: "full" });
  });

  it("names a space without the number when nobody says who reads it", async () => {
    const user = userEvent.setup();
    serve("member", { [`GET ${W}/spaces/{space_id}/audience`]: () => apiFailure("forbidden") });
    renderApp(path);
    const form = await named(user);

    await user.click(within(form).getByRole("combobox", WHERE));
    const [first] = within(await screen.findByRole("listbox")).getAllByRole("option");
    expect(first).toHaveTextContent(/^Recipes$/);
  });
});

describe("where the tokens in the list may go", () => {
  it("does not ask who reads each space before somebody makes a token", async () => {
    const { api } = serve("member");
    renderApp(path);
    await screen.findByRole("table", { name: "Your API tokens for Family" });
    expect(api.calls(`GET ${W}/spaces`)).toHaveLength(1);
    expect(api.calls(`GET ${W}/spaces/{space_id}/audience`)).toEqual([]);
  });
});
