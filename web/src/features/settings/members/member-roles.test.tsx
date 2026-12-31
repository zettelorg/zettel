import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { renderApp } from "@/test/render-app";
import { signedIn } from "@/test/people";
import { passwordOnly } from "@/test/sign-in";

import { aMember, anaAs, family, findToast, queryToast } from "../test-data";
import { ben, path, pick, roleOf, row, serve, W, workspace_id } from "./members-setup";

describe("changing a role", () => {
  it("sends exactly the role, shows it once the server has answered, and reloads the list", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id }, body }) => {
        await answer.promise;
        return give(user_id, body.role);
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    const select = await roleOf("Cy");
    // Not shown as done before it is.
    expect(await within(await row("Cy")).findByRole("status")).toHaveAccessibleName(
      "Changing the role of Cy",
    );
    expect(select).toHaveTextContent("Member");

    answer.resolve();
    await waitFor(() => expect(select).toHaveTextContent("Admin"));
    await waitFor(() =>
      expect(within(select.closest("tr") ?? select).queryByRole("status")).toBeNull(),
    );
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: testId("UserId", 3) }, query: {}, body: { role: "admin" } },
    ]);
    await waitFor(() => expect(api.calls(`GET ${W}/members`)).toHaveLength(2));
  });

  it("leaves the focus on the role while it waits and afterwards", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const { give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id }, body }) => {
        await answer.promise;
        return give(user_id, body.role);
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    const select = await roleOf("Cy");
    await within(await row("Cy")).findByRole("status");
    expect(select).toHaveFocus();
    expect(select).toBeEnabled();

    answer.resolve();
    await waitFor(() => expect(select).toHaveTextContent("Admin"));
    expect(select).toHaveFocus();
  });

  it("shows each person's change on its way, and each refusal, when two overlap", async () => {
    const user = userEvent.setup();
    const answers = { cy: deferred(), gus: deferred() };
    const { change } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id } }) => {
        if (user_id === testId("UserId", 3)) {
          await answers.cy.promise;
          return apiFailure("forbidden");
        }
        await answers.gus.promise;
        // Somebody removed Gus in the meantime: the list that comes next is without him.
        change(family.filter((member) => member.display_name !== "Gus"));
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    await pick(user, "Gus", "Member");
    expect(within(await row("Cy")).getByRole("status")).toBeInTheDocument();
    expect(within(await row("Gus")).getByRole("status")).toBeInTheDocument();

    answers.cy.resolve();
    expect(await screen.findByText(/^Cy's role was not changed\./)).toHaveTextContent(
      "Only an owner can make someone an owner, or change an owner's role.",
    );
    // Gus's is still on its way, and Cy's refusal stays when Gus's arrives.
    expect(within(await row("Gus")).getByRole("status")).toBeInTheDocument();
    answers.gus.resolve();
    expect(await screen.findByText(/^Gus's role was not changed\./)).toHaveTextContent(
      "Gus is no longer a member: someone has removed them in the meantime.",
    );
    // His row goes with the list that was asked for again. What is said about him stays.
    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Gus/ })).not.toBeInTheDocument(),
    );
    expect(screen.getByText(/^Gus's role was not changed\./)).toBeInTheDocument();
    expect(screen.getByText(/^Cy's role was not changed\./)).toBeInTheDocument();
    expect(queryToast("Mocked forbidden")).not.toBeInTheDocument();
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
  });

  it("takes no second change for somebody whose first one is still on its way", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async ({ path: { user_id }, body }) => {
        await answer.promise;
        return give(user_id, body.role);
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");
    await within(await row("Cy")).findByRole("status");
    await pick(user, "Cy", "Guest");
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    answer.resolve();

    await waitFor(() => expect(roleOf("Cy")).resolves.toHaveTextContent("Admin"));
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(1);
  });

  // The refusal is about the viewer, not about what they tried: they were made a member since.
  it("says that the viewer's own role has changed when that is why they may not", async () => {
    const user = userEvent.setup();
    let role: WorkspaceRole = "admin";
    mockApi({
      "GET /api/session": () => anaAs(role),
      "GET /api/auth/methods": passwordOnly,
      [`GET ${W}/members`]: () => listOf([aMember({ role }), ...family.slice(1)]),
      [`PATCH ${W}/members/{user_id}`]: () => {
        role = "member";
        return apiFailure("forbidden");
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Guest");

    expect(await screen.findByText(/^Cy's role was not changed\./)).toHaveTextContent(
      "Your own role in Family has changed: you are member now, and only admins and owners do this.",
    );
    expect(screen.queryByText(/Only an owner can/)).not.toBeInTheDocument();
    // And the page is the one a member gets.
    await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
  });

  // Everything in a workspace answers "not found" to somebody who was taken out of it. That says
  // nothing about Cy.
  it("does not say that Cy was removed when it is the viewer who was", async () => {
    const user = userEvent.setup();
    let removed = false;
    mockApi({
      "GET /api/session": () => (removed ? signedIn({ workspaces: [] }) : anaAs("owner")),
      "GET /api/auth/methods": passwordOnly,
      [`GET ${W}/members`]: () => (removed ? apiFailure("not_found") : listOf([...family])),
      [`PATCH ${W}/members/{user_id}`]: () => {
        removed = true;
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await pick(user, "Cy", "Admin");

    expect(await screen.findByRole("heading", { name: "Not found" })).toBeInTheDocument();
    expect(
      await findToast("Cy's role was not changed. You are no longer in Family."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Cy is no longer a member/)).not.toBeInTheDocument();
  });

  it("says a refusal once, in the dialog that asked, and not above the list as well", async () => {
    const user = userEvent.setup();
    serve("owner", { [`PATCH ${W}/members/{user_id}`]: () => apiFailure("last_owner") });
    renderApp(path);

    await pick(user, "Ben", "Member");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Lower role" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben's role was not changed. Family needs at least one owner.",
    );
    expect(screen.getAllByText(/^Ben's role was not changed\./)).toHaveLength(1);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(screen.queryByText(/^Ben's role was not changed\./)).not.toBeInTheDocument();
  });

  // The dialog asks for its sentence only once the session was asked again.
  it("tells a demoted admin in the dialog that their own role has changed", async () => {
    const user = userEvent.setup();
    let role: WorkspaceRole = "owner";
    mockApi({
      "GET /api/session": () => anaAs(role),
      "GET /api/auth/methods": passwordOnly,
      [`GET ${W}/members`]: () => listOf([aMember({ role }), ...family.slice(1)]),
      [`PATCH ${W}/members/{user_id}`]: () => {
        role = "member";
        return apiFailure("forbidden");
      },
    });
    renderApp(path);

    await pick(user, "Ben", "Member");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Lower role" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Ben's role was not changed. Your own role in Family has changed: you are member now, and only admins and owners do this.",
    );
    expect(dialog).not.toHaveTextContent("Only an owner can");
  });

  it("says it in a toast when the page was left before the server answered", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: async () => {
        await answer.promise;
        return apiFailure("last_owner");
      },
    });
    const { router } = renderApp(path);

    await pick(user, "Cy", "Guest");
    await within(await row("Cy")).findByRole("status");
    await act(() => router.navigate({ to: "/account/profile" }));
    await screen.findByRole("heading", { name: "Profile" });
    answer.resolve();

    expect(
      await findToast(
        "Cy's role was not changed. Family needs at least one owner. Make someone else an owner first.",
      ),
    ).toBeInTheDocument();
  });

  it("explains last_owner with what to do, and reloads the list that was out of date", async () => {
    const user = userEvent.setup();
    const { api } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: () => apiFailure("last_owner"),
    });
    renderApp(path);

    await pick(user, "Cy", "Guest");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Cy's role was not changed. Family needs at least one owner. Make someone else an owner first.",
    );
    expect(await roleOf("Cy")).toHaveTextContent("Member");
    expect(queryToast("Mocked last_owner")).not.toBeInTheDocument();
    await waitFor(() => expect(api.calls(`GET ${W}/members`)).toHaveLength(2));
  });

  it("asks who the viewer is now when the server says they may not", async () => {
    const user = userEvent.setup();
    const { api } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: () => apiFailure("forbidden"),
    });
    renderApp(path);
    await pick(user, "Cy", "Guest");
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(1));
  });

  it("asks before lowering an admin, whose open invites end with the role", async () => {
    const user = userEvent.setup();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    renderApp(path);

    await pick(user, "Ben", "Member");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Lower the role of Ben to Member?",
    });
    expect(dialog).toHaveTextContent(
      "The invites they made that are still open stop working at once.",
    );
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Lower role" }));
    await waitFor(() =>
      expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([
        { path: { workspace_id, user_id: ben }, query: {}, body: { role: "member" } },
      ]),
    );
  });

  it("does not ask before a change that the same click could undo", async () => {
    const user = userEvent.setup();
    const { api, give } = serve("owner", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    renderApp(path);
    // Up, and down without leaving the admins or without having been one.
    await pick(user, "Cy", "Admin");
    await pick(user, "Gus", "Member");
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(2));
    await pick(user, "Gus", "Guest");
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(3));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("asks before the viewer lowers their own role, and then reads the session", async () => {
    const user = userEvent.setup();
    const { api, give } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    renderApp(path);

    await pick(user, "Ana", "Member");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Lower your own role to Member?",
    });
    expect(dialog).toHaveTextContent("You cannot undo this yourself");
    expect(dialog).toHaveTextContent("The invites you made that are still open stop working.");
    expect(api.calls(`PATCH ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Lower my role" }));
    await waitFor(() => expect(api.calls(`PATCH ${W}/members/{user_id}`)).toHaveLength(1));
    // What the viewer may do now comes with the session.
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(1));
  });

  it("does not ask for a list that someone who made themselves a guest may not see", async () => {
    const user = userEvent.setup();
    let role: WorkspaceRole = "admin";
    const api = mockApi({
      "GET /api/session": () => anaAs(role),
      "GET /api/auth/methods": passwordOnly,
      // The server refuses a guest. A toast would say so if the page asked.
      [`GET ${W}/members`]: () =>
        role === "guest"
          ? apiFailure("forbidden")
          : listOf([aMember({ role }), ...family.slice(1)]),
      [`PATCH ${W}/members/{user_id}`]: () => {
        role = "guest";
        return aMember({ role });
      },
    });
    renderApp(path);

    await pick(user, "Ana", "Guest");
    await user.click(await screen.findByRole("button", { name: "Lower my role" }));

    expect(await screen.findByRole("note")).toHaveTextContent(/Guests of Family cannot see/);
    expect(api.calls(`GET ${W}/members`)).toHaveLength(1);
    expect(queryToast("Mocked forbidden")).not.toBeInTheDocument();
  });
});
