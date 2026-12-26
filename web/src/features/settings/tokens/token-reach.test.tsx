import { screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { aToken, queryToast } from "../test-data";
import { backup, openForm, path, row, secret, serve, unused, W } from "./tokens-setup";

describe("what an AI assistant may do with a new token", () => {
  const box = { name: "AI assistants may write with it too" };

  async function fill(user: UserEvent, scope: string) {
    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Claude Code on the laptop");
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: scope }));
    return form;
  }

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
      "Without this, an AI assistant that connects with the token can only read.",
    );
    expect(within(form).queryByRole("note")).not.toBeInTheDocument();

    await user.click(within(form).getByRole("checkbox", box));
    expect(within(form).getByRole("note")).toHaveTextContent(
      "An AI client with this token can copy anything you can read into any page you can write, also one that guests read. A page it reads can talk it into that.",
    );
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

  it("says that the space a token was to be for cannot be opened any more", async () => {
    const user = userEvent.setup();
    serve("member", { [`POST ${W}/tokens`]: () => apiFailure("not_found") });
    renderApp(path);

    const form = await fill(user, "Read and write");
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "The space this token was to be for is gone, or you can no longer open it. Choose another place.",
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
    expect(whole).toHaveTextContent("AI assistants only read");
    expect(within(whole).queryByText("AI may write")).not.toBeInTheDocument();

    const consented = await row("Importer");
    expect(consented).toHaveTextContent("Whole workspace");
    expect(within(consented).getByText("AI may write")).toBeInTheDocument();

    const confined = await row("Space bot");
    expect(confined).toHaveTextContent("One space");
    expect(confined).not.toHaveTextContent("AI");
  });
});
