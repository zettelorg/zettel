import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";

import { readStored } from "@/lib/storage";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { setupLink } from "./use-setup";

const token = "5e".repeat(32);

// The page keeps the token of its link for as long as the document lives.
afterEach(() => {
  setupLink.forget();
});
const unclaimed = () => ({ state: "setup_required" }) as const;
const anonymous = () => ({ state: "anonymous" }) as const;

async function open(path = `/setup#${token}`) {
  const app = renderApp(path);
  await screen.findByRole("heading", { level: 1 });
  return { ...app, user: userEvent.setup() };
}

async function fillIn(
  user: ReturnType<typeof userEvent.setup>,
  password = "correct horse battery",
) {
  await user.type(screen.getByLabelText("Your name"), "Ana");
  await user.type(screen.getByLabelText("Email address"), "ana@example.org");
  await user.type(screen.getByLabelText("Password"), password);
  await user.type(screen.getByLabelText("Workspace name"), "Family");
}

const button = () => screen.getByRole("button", { name: "Set up Zettel" });

describe("setting the server up", () => {
  it("sends what was typed with the token of the link, and opens the new workspace", async () => {
    const api = mockApi({ "GET /api/session": unclaimed, "POST /api/setup": () => aPerson() });
    const { user, router } = await open();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Set up Zettel");
    await fillIn(user);
    await user.click(button());

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    expect(api.calls("POST /api/setup")).toEqual([
      {
        path: null,
        query: {},
        body: {
          token,
          email: "ana@example.org",
          display_name: "Ana",
          password: "correct horse battery",
          workspace_name: "Family",
        },
      },
    ]);
    expect(api.calls("GET /api/session")).toHaveLength(1);
    expect(readStored("person")).toBe(aPerson().user_id);
  });

  it("signs in, or says how to, when only the answer got lost", async () => {
    const login = [() => aPerson(), () => apiFailure("unavailable")];
    mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": () => apiFailure("already_done"),
      "POST /api/auth/login": () => login.shift()?.() ?? apiFailure("internal"),
    });
    const first = await open();
    await fillIn(first.user);
    await first.user.click(button());
    await waitFor(() => expect(first.router.state.location.pathname).toBe("/w/family"));
    first.unmount();
    first.queryClient.clear();

    const { user } = await open();
    await fillIn(user);
    await user.click(button());
    expect(
      await screen.findByRole("heading", { level: 1, name: "Zettel is set up" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
      "href",
      "/login?password=true",
    );
    expect(screen.queryByText(/Somebody else/)).not.toBeInTheDocument();
  });

  it("takes the token out of the address before anything is typed", async () => {
    mockApi({ "GET /api/session": unclaimed });
    const { router } = await open();
    await waitFor(() => expect(router.state.location.href).toBe("/setup"));
    expect(screen.getByLabelText("Your name")).toBeInTheDocument();
  });

  it("is named by its heading, and tells a password manager what each field is", async () => {
    mockApi({ "GET /api/session": unclaimed });
    await open();
    expect(screen.getByRole("main")).toContainElement(screen.getByRole("heading", { level: 1 }));
    expect(document.title).toBe("Set up Zettel · Zettel");
    expect(screen.getByLabelText("Your name")).toHaveAttribute("autocomplete", "name");
    expect(screen.getByLabelText("Email address")).toHaveAttribute("autocomplete", "username");
    expect(screen.getByLabelText("Password")).toHaveAttribute("autocomplete", "new-password");
    expect(screen.getByLabelText("Workspace name")).toHaveAttribute("autocomplete", "off");
  });

  it("says which address the workspace gets, while its name is typed", async () => {
    mockApi({ "GET /api/session": unclaimed });
    const { user } = await open();
    const name = screen.getByLabelText("Workspace name");
    await user.type(name, "Smith Family!");
    expect(name).toHaveAccessibleDescription(/\/w\/smith-family/);
  });

  it("asks for a longer password before it bothers the server", async () => {
    const api = mockApi({ "GET /api/session": unclaimed, "POST /api/setup": () => aPerson() });
    const { user } = await open();
    await fillIn(user, "too short");
    await user.click(button());
    // The rule, and how far off this one is.
    expect(screen.getByLabelText("Password")).toHaveAccessibleDescription(
      "At least 10 characters. This one has 9.",
    );
    expect(api.calls("POST /api/setup")).toEqual([]);
  });

  it.each([
    ["Your name", "Enter your name."],
    ["Email address", "Enter your email address."],
    ["Workspace name", "Give the workspace a name."],
  ])("asks for '%s' when it is left empty", async (label, message) => {
    const api = mockApi({ "GET /api/session": unclaimed, "POST /api/setup": () => aPerson() });
    const { user } = await open();
    await fillIn(user);
    await user.clear(screen.getByLabelText(label));
    await user.click(button());
    expect(screen.getByLabelText(label)).toHaveAccessibleDescription(new RegExp(message));
    expect(api.calls("POST /api/setup")).toEqual([]);
  });

  it.each([
    ["display_name", "Your name"],
    ["email", "Email address"],
    ["password", "Password"],
    ["workspace_name", "Workspace name"],
  ])("shows a message about %s next to its input", async (field, label) => {
    mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": () => apiFailure("bad_request", { field, message: "is not right" }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(button());
    await waitFor(() => expect(screen.getByLabelText(label)).toBeInvalid());
    expect(screen.getByLabelText(label)).toHaveAccessibleDescription(/Is not right/);
    expect(screen.getByLabelText(label)).toHaveFocus();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says how long to wait after too many attempts", async () => {
    mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": () => apiFailure("rate_limited", { retryAfter: 120 }),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(button());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many attempts. Wait 2 minutes, then try again.",
    );
    expect(button()).toHaveAttribute("aria-disabled", "true");
  });

  it("cannot be sent twice, and stays busy until the workspace is open", async () => {
    const answer = deferred();
    const api = mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": async () => {
        await answer.promise;
        return aPerson();
      },
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(button());
    await waitFor(() => expect(button()).toHaveAttribute("aria-busy", "true"));
    await user.click(button());
    expect(api.calls("POST /api/setup")).toHaveLength(1);

    answer.resolve();
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    // Never the page for a server that somebody else set up.
    expect(screen.queryByText(/already set up/)).not.toBeInTheDocument();
  });
});

describe("a setup link that cannot be used", () => {
  it("says where the link is when the address has none", async () => {
    mockApi({ "GET /api/session": unclaimed });
    await open("/setup");
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Open the setup link");
    expect(screen.getByText(/Set up Zettel: https:/)).toBeInTheDocument();
    expect(screen.queryByLabelText("Password")).not.toBeInTheDocument();
  });

  it("says that a link is cut short", async () => {
    mockApi({ "GET /api/session": unclaimed });
    const { router } = await open("/setup#5e5e5e");
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
      "This setup link is not complete",
    );
    expect(screen.getByText(/Copy the whole link/)).toBeInTheDocument();
    expect(screen.getByText(/Set up Zettel: https:/)).toBeInTheDocument();
    await waitFor(() => expect(router.state.location.href).toBe("/setup"));
  });

  it("says how to get a new link when the server no longer takes this one", async () => {
    mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": () => apiFailure("link_invalid"),
    });
    const { user } = await open();
    await fillIn(user);
    await user.click(button());
    expect(
      await screen.findByRole("heading", { level: 1, name: "This setup link no longer works" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Restart the server/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveFocus());
    expect(screen.queryByLabelText("Password")).not.toBeInTheDocument();
  });

  it("takes a new link that is pasted into the same tab", async () => {
    const other = "6f".repeat(32);
    const api = mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": () => apiFailure("link_invalid"),
    });
    const { user, router } = await open();
    await fillIn(user);
    await user.click(button());
    await screen.findByRole("heading", { level: 1, name: "This setup link no longer works" });

    api.mock({ "POST /api/setup": () => aPerson() });
    act(() => router.history.push(`/setup#${other}`));
    expect(await screen.findByLabelText("Your name")).toHaveValue("");
    await fillIn(user);
    await user.click(button());
    await waitFor(() =>
      expect(api.calls("POST /api/setup")[1]?.body).toMatchObject({ token: other }),
    );
  });

  it("sends someone to the sign-in page once the server is set up", async () => {
    mockApi({ "GET /api/session": anonymous });
    await open();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Zettel is already set up");
    expect(screen.getByText(/no longer valid/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute("href", "/login");
  });

  it("sends someone who is signed in to the app", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    await open();
    expect(screen.getByRole("link", { name: "Open Zettel" })).toHaveAttribute("href", "/");
  });

  it("finds out that somebody else was faster", async () => {
    const api = mockApi({
      "GET /api/session": unclaimed,
      "POST /api/setup": () => apiFailure("conflict"),
    });
    const { user } = await open();
    await fillIn(user);
    api.mock({ "GET /api/session": anonymous });
    await user.click(button());
    expect(
      await screen.findByRole("heading", { level: 1, name: "Zettel is already set up" }),
    ).toBeInTheDocument();
  });
});
