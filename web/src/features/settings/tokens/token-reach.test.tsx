import { screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { aToken, queryToast } from "../test-data";
import {
  backup,
  chooseWhere,
  EVERYWHERE,
  openForm,
  path,
  row,
  secret,
  serve,
  unused,
  W,
} from "./tokens-setup";

describe("what an AI assistant may do with a new token", () => {
  const box = { name: "AI assistants may write through Zettel's built-in connection" };

  async function fill(user: UserEvent, scope: string) {
    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Claude Code on the laptop");
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: scope }));
    // The box is about a token for the whole workspace.
    if (fitsInSpace(scope)) await chooseWhere(user, form, EVERYWHERE);
    return form;
  }

  /** A token that shares or administers is for the whole workspace without being asked. */
  const fitsInSpace = (scope: string) => scope === "Read only" || scope === "Read and write";

  const sent = (api: ReturnType<typeof serve>["api"]) => api.calls(`POST ${W}/tokens`)[0]?.body;
  const made = { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) };

  it("is not asked about a token that only reads", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", made);
    renderApp(path);

    const form = await fill(user, "Read only");
    expect(within(form).queryByRole("checkbox")).not.toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(sent(api)).toMatchObject({ reach: { kind: "workspace", mcp: "refused" } });
  });

  it("is off at first, and says in plain words what ticking it risks", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);

    const form = await fill(user, "Read and write");
    expect(within(form).getByRole("checkbox", box)).not.toBeChecked();
    expect(within(form).getByRole("checkbox", box)).toHaveAccessibleDescription(
      "Without this, the built-in connection for AI assistants only reads with this token.",
    );
    expect(within(form).getAllByRole("note")).toHaveLength(1);

    await user.click(within(form).getByRole("checkbox", box));
    // Word for word as the documentation has it, with what else this scope can do.
    expect(within(form).getAllByRole("note")[1]).toHaveTextContent(
      "An AI client with this token can copy anything you can read into any page you can write, also one that guests read. It can also replace or remove what is written on pages and move pages or put them in the trash. A page it reads can talk it into that. Choose one space unless you need this.",
    );
  });

  // The box is no lock: the token itself can do all of its scope, by other ways.
  it("says that the token does all it may over the API and the command line anyway", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);

    const form = await fill(user, "Read and write");
    expect(within(form).getByRole("note")).toHaveTextContent(
      "This box is about the built-in connection only. Over the API and the ztl command line the token always does everything chosen above, and an assistant that can run commands can use those. For an assistant that should only read, choose “Read only”.",
    );
  });

  // Each scope includes the ones before it, and so does what is warned about.
  it.each([
    [
      "Read, write, share and delete",
      "It can also replace or remove what is written on pages, move pages or put them in the trash, share pages and spaces with other people and delete pages and spaces for good.",
    ],
    [
      "Everything, and administer",
      "share pages and spaces with other people, delete pages and spaces for good and change people's roles and who is in which group.",
    ],
  ])("warns about all that a token with %s lets an assistant do", async (scope, harm) => {
    const user = userEvent.setup();
    serve("admin", made);
    renderApp(path);

    const form = await fill(user, scope);
    await user.click(within(form).getByRole("checkbox", box));
    const warning = within(form).getAllByRole("note")[1];
    expect(warning).toHaveTextContent(harm);
    expect(warning).toHaveTextContent("copy anything you can read into any page you can write");
    expect(warning).toHaveTextContent(
      "Choose “Read and write” and one space unless you need this.",
    );
    // No token can do this, so nothing says it can.
    expect(warning).not.toHaveTextContent(/add or remove members/);
  });

  it("sends the consent only when the box is ticked", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", made);
    renderApp(path);

    const form = await fill(user, "Read, write, share and delete");
    await user.click(within(form).getByRole("checkbox", box));
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(sent(api)).toEqual({
      name: "Claude Code on the laptop",
      scope: "full",
      reach: { kind: "workspace", mcp: "allowed" },
      lifetime: "quarter",
    });
  });

  // The server refuses the consent for a token that only reads.
  it("drops the consent when the token is changed to read only afterwards", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", made);
    renderApp(path);

    const form = await fill(user, "Read and write");
    await user.click(within(form).getByRole("checkbox", box));
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: "Read only" }));
    expect(within(form).queryByRole("checkbox")).not.toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(sent(api)).toMatchObject({
      scope: "read",
      reach: { kind: "workspace", mcp: "refused" },
    });
  });

  it("shows the server's word on where the token may go next to that choice", async () => {
    const user = userEvent.setup();
    serve("member", {
      [`POST ${W}/tokens`]: () =>
        apiFailure("bad_request", {
          message: "a token that only reads cannot write",
          field: "reach",
        }),
    });
    renderApp(path);

    const form = await fill(user, "Read and write");
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "A token that only reads cannot write",
    );
    expect(within(form).getByLabelText("Name")).toBeValid();
  });

  it("says that the space was closed to the person meanwhile, and to choose another place", async () => {
    const user = userEvent.setup();
    serve("member", { [`POST ${W}/tokens`]: () => apiFailure("not_found") });
    renderApp(path);

    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Importer");
    await chooseWhere(user, form, /^Recipes/);
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "This space is gone, or you can no longer open it. Choose another place for the token.",
    );
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
  });
});

describe("where a token may go", () => {
  it("is said for each token, and whether an AI assistant may write with it", async () => {
    const { change } = serve("member");
    change([
      backup,
      aToken({ ...unused, reach: { kind: "workspace", mcp: "allowed" } }),
      aToken({
        id: testId("ApiTokenId", 4),
        name: "Space bot",
        reach: { kind: "space", space_id: testId("SpaceId", 1) },
      }),
    ]);
    renderApp(path);

    const whole = await row("Backup script");
    expect(whole).toHaveTextContent("Whole workspace");
    // Only about Zettel's own connection: over the API the token does all of its scope.
    expect(whole).toHaveTextContent("Built-in AI connection: reads only");
    expect(within(whole).queryByText("AI may write")).not.toBeInTheDocument();

    const consented = await row("Importer");
    expect(consented).toHaveTextContent("Built-in AI connection: may write");
    expect(within(consented).getByText("AI may write")).toBeInTheDocument();

    // By the name of its space, which is one the person can open.
    const confined = await row("Space bot");
    expect(confined).toHaveTextContent("Recipes");
    expect(confined).toHaveTextContent("This space only");
    expect(confined).not.toHaveTextContent("AI");
  });
});
