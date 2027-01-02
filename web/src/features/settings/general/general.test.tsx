import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { MeaningInfo, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { anaAs, queryToast } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/general";
const workspace_id = testId("WorkspaceId", 1);

describe("the export", () => {
  it.each<WorkspaceRole>(["owner", "member", "guest"])(
    "is offered to a %s, who gets what they can open",
    async (role) => {
      mockApi({ "GET /api/session": () => anaAs(role) });
      renderApp(path);
      const section = await screen.findByRole("region", { name: "Export" });
      expect(section).toHaveTextContent("The export has the pages that you can open.");
      const address = `/api/workspaces/${workspace_id}/export`;
      const markdown = within(section).getByRole("link", { name: "As Markdown" });
      expect(markdown).toHaveAttribute("href", `${address}?format=markdown`);
      expect(markdown).toHaveAttribute("download");
      const html = within(section).getByRole("link", { name: "As HTML" });
      expect(html).toHaveAttribute("href", `${address}?format=html`);
    },
  );
});

describe("where the text of the pages goes for search by meaning", () => {
  const MEANING = `GET ${W}/search/meaning` as const;

  it("is told with the address, and asked for anew each time", async () => {
    const api = mockApi({
      "GET /api/session": () => anaAs("member"),
      [MEANING]: () => ({
        read_by: "another_computer",
        destination: { origin: "https://api.example.org", place: "outside" },
        model: "bge-m3",
      }),
    });
    const app = { user: userEvent.setup(), ...renderApp(path) };
    const section = await screen.findByRole("region", { name: "Search by meaning" });
    expect(section).toHaveTextContent(
      "goes to api.example.org, to the model bge-m3. So does what people say about these pages, and whatever anybody searches for. That is outside of this server",
    );
    expect(section).toHaveTextContent("In a space that is closed to the assistant, search finds");
    const { user, router } = app;
    await user.click(screen.getByRole("link", { name: "Members" }));
    await waitFor(() => expect(router.state.location.pathname).toMatch(/members$/));
    await user.click(screen.getByRole("link", { name: "General" }));
    await waitFor(() => expect(api.calls(MEANING)).toHaveLength(2));
  });

  it("is told to a guest without the address", async () => {
    mockApi({
      "GET /api/session": () => anaAs("guest"),
      [MEANING]: () => ({ read_by: "another_computer_untold" }),
    });
    renderApp(path);
    const section = await screen.findByRole("region", { name: "Search by meaning" });
    expect(section).toHaveTextContent("goes to another computer, which reads it");
  });

  it("is not left out when nobody can say it", async () => {
    let isDown = true;
    mockApi({
      "GET /api/session": () => anaAs("member"),
      [MEANING]: () => (isDown ? apiFailure("unavailable") : { read_by: "this_server" }),
    });
    const user = userEvent.setup();
    renderApp(path);
    const section = await screen.findByRole("region", { name: "Search by meaning" });
    expect(section).toHaveTextContent("Could not load where the text of the pages goes.");
    isDown = false;
    await user.click(within(section).getByRole("button", { name: "Try again" }));
    expect(await screen.findByText(/nothing leaves it for that/)).toBeVisible();
  });

  it("is not told as it was before while somebody tries again", async () => {
    let answer: () => MeaningInfo | Promise<MeaningInfo> = () => ({ read_by: "this_server" });
    mockApi({ "GET /api/session": () => anaAs("member"), [MEANING]: () => answer() });
    const user = userEvent.setup();
    const { queryClient } = renderApp(path);
    await screen.findByText(/nothing leaves it for that/);
    answer = () => Promise.reject(new TypeError("no network"));
    await act(() => queryClient.invalidateQueries({ queryKey: keys.meaning(workspace_id) }));
    const again = await screen.findByRole("button", { name: "Try again" });
    let arrive: (info: MeaningInfo) => void = () => undefined;
    answer = () => new Promise((resolve) => (arrive = resolve));
    await user.click(again);
    await waitFor(() => expect(again).toHaveAttribute("aria-busy", "true"));
    expect(screen.queryByText(/nothing leaves it for that/)).not.toBeInTheDocument();
    act(() => arrive({ read_by: "another_computer_untold" }));
    expect(await screen.findByText(/goes to another computer/)).toBeVisible();
  });

  it("is nowhere with the model of the server", async () => {
    mockApi({ "GET /api/session": () => anaAs("member") });
    renderApp(path);
    const section = await screen.findByRole("region", { name: "Search by meaning" });
    expect(section).toHaveTextContent("nothing leaves it for that");
  });

  it("is not spoken of where no model reads", async () => {
    const api = mockApi({
      "GET /api/session": () => anaAs("member"),
      [MEANING]: () => ({ read_by: "nobody" }),
    });
    renderApp(path);
    await screen.findByRole("region", { name: "Export" });
    await waitFor(() => expect(api.calls(MEANING)).toHaveLength(1));
    expect(screen.queryByRole("region", { name: "Search by meaning" })).not.toBeInTheDocument();
  });
});

describe("the name", () => {
  it("is saved with exactly what was typed, and says so only afterwards", async () => {
    const user = userEvent.setup();
    let name = "Family";
    const api = mockApi({
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "admin", name })] }),
      [`PATCH ${W}`]: ({ body }) => {
        name = body.name;
        return aWorkspace({ role: "admin", name });
      },
    });
    renderApp(path);

    const field = await screen.findByLabelText("Workspace name");
    expect(field).toHaveValue("Family");
    const save = screen.getByRole("button", { name: "Save name" });
    expect(save).toBeDisabled();
    expect(screen.queryByText("Saved")).not.toBeInTheDocument();

    await user.clear(field);
    await user.type(field, "The Smiths");
    await user.click(save);

    expect(await screen.findByText("Saved")).toBeInTheDocument();
    expect(api.calls(`PATCH ${W}`)).toEqual([
      { path: { workspace_id }, query: {}, body: { name: "The Smiths" } },
    ]);
    // The rest of the app learns the new name from the session.
    expect(
      await screen.findByRole("navigation", { name: "The Smiths settings" }),
    ).toBeInTheDocument();
  });

  it("shows a refusal next to the field and keeps what was typed", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/session": () => anaAs("admin"),
      [`PATCH ${W}`]: () =>
        apiFailure("bad_request", { message: "workspace name is too long", field: "name" }),
    });
    renderApp(path);

    const field = await screen.findByLabelText("Workspace name");
    await user.type(field, " and friends");
    await user.click(screen.getByRole("button", { name: "Save name" }));

    expect(await screen.findByText("Workspace name is too long")).toBeInTheDocument();
    expect(field).toHaveValue("Family and friends");
    expect(field).toBeInvalid();
    expect(screen.queryByText("Saved")).not.toBeInTheDocument();
  });

  it.each<WorkspaceRole>(["member", "guest"])("cannot be changed by a %s", async (role) => {
    mockApi({ "GET /api/session": () => anaAs(role) });
    renderApp(path);
    await screen.findByRole("heading", { name: "General", level: 1 });
    expect(screen.queryByLabelText("Workspace name")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save name" })).not.toBeInTheDocument();
    expect(screen.getByText(/Only admins and owners can change the name/)).toBeInTheDocument();
  });
});

describe("deleting the workspace", () => {
  it.each<WorkspaceRole>(["admin", "member", "guest"])("is not offered to a %s", async (role) => {
    mockApi({ "GET /api/session": () => anaAs(role) });
    renderApp(path);
    await screen.findByRole("heading", { name: "General", level: 1 });
    expect(screen.queryByRole("heading", { name: "Delete workspace" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Delete/ })).not.toBeInTheDocument();
  });

  it("needs the address typed, sends it, and leaves for what is left", async () => {
    const user = userEvent.setup();
    let workspaces = [aWorkspace({ role: "owner" })];
    const api = mockApi({
      "GET /api/session": () => signedIn({ workspaces }),
      [`DELETE ${W}`]: () => {
        workspaces = [];
        return null;
      },
    });
    const { router } = renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Delete workspace…" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete Family for everyone?" });
    expect(dialog).toHaveTextContent("This cannot be undone");
    // The rows go in the background, and a backup keeps them.
    expect(dialog).toHaveTextContent(
      "Nobody can open it from then on. Its text and files are erased from the server within minutes. Backups that were made before still have it.",
    );
    const confirm = within(dialog).getByRole("button", { name: "Delete workspace" });
    expect(confirm).toBeDisabled();

    const field = within(dialog).getByLabelText("Type family to confirm");
    await user.type(field, "famil");
    expect(confirm).toBeDisabled();
    await user.type(field, "y");
    await user.click(confirm);

    await waitFor(() => expect(router.state.location.pathname).toBe("/no-workspace"));
    expect(api.calls(`DELETE ${W}`)).toEqual([
      { path: { workspace_id }, query: { confirm: "family" }, body: null },
    ]);
  });

  // After "Cancel" the workspace would be deleted all the same: the request cannot be called back.
  it("cannot be left while the request is on its way", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/session": () => anaAs("owner"),
      [`DELETE ${W}`]: () => new Promise(() => undefined),
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Delete workspace…" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Type family to confirm"), "family");
    await user.click(within(dialog).getByRole("button", { name: "Delete workspace" }));

    expect(await within(dialog).findByRole("button", { name: "Cancel" })).toBeDisabled();
    await user.keyboard("{Escape}");
    await user.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.getByRole("dialog", { name: "Delete Family for everyone?" })).toBeInTheDocument();
  });

  it("stays open and says that nobody knows whether it was deleted, when the server broke over it", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/session": () => anaAs("owner"),
      [`DELETE ${W}`]: () => apiFailure("unavailable"),
    });
    const { router } = renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Delete workspace…" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Type family to confirm"), "family");
    await user.click(within(dialog).getByRole("button", { name: "Delete workspace" }));

    // Said in the dialog, where the person is looking, and not in a toast as well.
    const unknown =
      "We don't know if Family was deleted. The server did not say. What is shown here was asked for again: check it before you do anything else.";
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(unknown);
    // Deleting it a second time is the one thing not to do before looking.
    expect(alert).not.toHaveTextContent(/try again/i);
    expect(queryToast(unknown)).not.toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(path);
  });
});

describe("leaving the workspace", () => {
  it.each<WorkspaceRole>(["guest", "member", "admin", "owner"])(
    "is offered to a %s",
    async (role) => {
      mockApi({ "GET /api/session": () => anaAs(role) });
      renderApp(path);
      expect(await screen.findByRole("button", { name: "Leave workspace…" })).toBeInTheDocument();
    },
  );

  it("asks first, removes the person themselves, and goes to what is left", async () => {
    const user = userEvent.setup();
    let workspaces = [aWorkspace()];
    const api = mockApi({
      "GET /api/session": () => signedIn({ workspaces }),
      [`DELETE ${W}/members/{user_id}`]: () => {
        workspaces = [];
        return null;
      },
    });
    const { router } = renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Leave workspace…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Leave Family?" });
    expect(dialog).toHaveTextContent("someone has to invite you again");
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Leave workspace" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/no-workspace"));
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: testId("UserId", 1) }, query: {}, body: null },
    ]);
  });

  it("tells the only owner what to do first, once", async () => {
    const user = userEvent.setup();
    mockApi({
      "GET /api/session": () => anaAs("owner"),
      [`DELETE ${W}/members/{user_id}`]: () => apiFailure("last_owner"),
    });
    const { router } = renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Leave workspace…" }));
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Leave workspace" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "You are the only owner of Family. Make someone else an owner first, on the Members page, then leave.",
    );
    // The dialog says it, so no toast repeats the server's words.
    expect(queryToast("Mocked last_owner")).not.toBeInTheDocument();
    expect(router.state.location.pathname).toBe(path);
  });
});
