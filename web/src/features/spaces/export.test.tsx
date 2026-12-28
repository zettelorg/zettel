import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { renderApp } from "@/test/render-app";
import { workspace_id } from "@/test/sharing";

import { general, path, row, serveSpaces } from "./testing";

describe("the export of a space", () => {
  it("is either content, by a link that the browser saves", async () => {
    const user = userEvent.setup();
    serveSpaces("member");
    renderApp(path);
    await user.click(
      within(await row("General")).getByRole("button", { name: "Actions for General" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Export" }));
    const html = await screen.findByRole("menuitem", { name: "As HTML" });
    const export_ = `/api/workspaces/${workspace_id}/spaces/${general.id}/export`;
    expect(html).toHaveAttribute("href", `${export_}?format=html`);
    expect(html).toHaveAttribute("download");
    expect(screen.getByRole("menuitem", { name: "As Markdown" })).toHaveAttribute(
      "href",
      `${export_}?format=markdown`,
    );
  });
});
