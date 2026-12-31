import { within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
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
  serve,
  unused,
  W,
} from "./tokens-setup";

describe("what the server says about where a new token may go", () => {
  it("is shown next to that choice", async () => {
    const user = userEvent.setup();
    serve("member", {
      [`POST ${W}/tokens`]: () =>
        apiFailure("bad_request", {
          message: "this scope does not go with this reach",
          field: "reach",
        }),
    });
    renderApp(path);

    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Claude Code on the laptop");
    await chooseWhere(user, form, EVERYWHERE);
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "This scope does not go with this reach",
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
  it("is said for each token", async () => {
    const { change } = serve("member");
    change([
      backup,
      aToken({
        id: testId("ApiTokenId", 4),
        name: "Space bot",
        reach: { kind: "space", space_id: testId("SpaceId", 1) },
      }),
    ]);
    renderApp(path);

    expect(await row("Backup script")).toHaveTextContent("Whole workspace");
    // By the name of its space, which is one the person can open.
    const confined = await row("Space bot");
    expect(confined).toHaveTextContent("Recipes");
    expect(confined).toHaveTextContent("This space only");
  });

  it("says of a token that was refused to AI clients that they only read with it, and of no other", async () => {
    const { change } = serve("member");
    change([
      aToken({ ...unused, reach: { kind: "workspace", mcp: "refused" } }),
      aToken({ id: testId("ApiTokenId", 4), name: "New one", scope: "write" }),
      aToken({
        id: testId("ApiTokenId", 5),
        name: "Space bot",
        reach: { kind: "space", space_id: testId("SpaceId", 1) },
      }),
    ]);
    renderApp(path);

    expect(await row("Importer")).toHaveTextContent("AI clients only read");
    expect(await row("New one")).not.toHaveTextContent("AI clients");
    expect(await row("Space bot")).not.toHaveTextContent("AI clients");
  });
});
