import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

const path = "/account/profile";

describe("the pages of an account", () => {
  it("are Profile and Security, with the open one marked", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    renderApp(path);
    const nav = await screen.findByRole("navigation", { name: "Your account" });
    const links = within(nav).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(["Profile", "Security"]);
    expect(links[0]).toHaveAttribute("aria-current", "page");
    expect(links[1]).toHaveAttribute("href", "/account/security");
  });
});

describe("the profile", () => {
  it("shows who is signed in, and the address they sign in with", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    renderApp(path);
    expect(await screen.findByLabelText("Name")).toHaveValue("Ana");
    expect(screen.getByText("ana@example.org")).toBeInTheDocument();
  });

  it("saves exactly the name that was typed, and says so only afterwards", async () => {
    const user = userEvent.setup();
    const api = mockApi({
      "GET /api/session": () => signedIn(),
      "PATCH /api/me": ({ body }) => aPerson({ display_name: body.display_name }),
    });
    const { queryClient } = renderApp(path);

    const field = await screen.findByLabelText("Name");
    const save = screen.getByRole("button", { name: "Save name" });
    expect(save).toBeDisabled();
    await user.clear(field);
    await user.type(field, "  Ana Lima ");
    expect(screen.queryByText("Saved")).not.toBeInTheDocument();
    await user.click(save);

    expect(await screen.findByText("Saved")).toBeInTheDocument();
    expect(api.calls("PATCH /api/me")).toEqual([
      { path: null, query: {}, body: { display_name: "Ana Lima" } },
    ]);
    // Every screen reads the person from the session, which now has the answer.
    expect(queryClient.getQueryData(["session"])).toEqual(signedIn({ display_name: "Ana Lima" }));
    expect(api.calls("GET /api/session")).toHaveLength(1);
  });

  it("shows a refusal next to the field and keeps what was typed", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/session": () => signedIn(),
      "PATCH /api/me": () =>
        apiFailure("bad_request", { message: "name has a line break", field: "display_name" }),
    });
    renderApp(path);

    const field = await screen.findByLabelText("Name");
    await user.type(field, "!");
    await user.click(screen.getByRole("button", { name: "Save name" }));

    expect(await screen.findByText("Name has a line break")).toBeInTheDocument();
    expect(field).toHaveValue("Ana!");
    expect(field).toBeInvalid();
    await waitFor(() => expect(screen.queryByText("Saved")).not.toBeInTheDocument());
  });

  it("does not send an empty name", async () => {
    const user = userEvent.setup();
    mockApi({ "GET /api/session": () => signedIn() });
    renderApp(path);
    const field = await screen.findByLabelText("Name");
    await user.clear(field);
    await user.type(field, "   {Enter}");
    expect(screen.getByRole("button", { name: "Save name" })).toBeDisabled();
  });
});
