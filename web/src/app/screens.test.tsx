import { useSuspenseQuery } from "@tanstack/react-query";
import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { apiFailure, mockApi } from "@/test/api-mock";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

/** A screen that loads something, in place of a real one. */
function LoadingScreen() {
  const { id } = aWorkspace();
  const { data } = useSuspenseQuery({
    queryKey: keys.workspace(id),
    queryFn: () => request("GET /api/workspaces/{workspace_id}", { path: { workspace_id: id } }),
  });
  return <h1>Loaded {data.name}</h1>;
}
vi.mock("@/features/account", () => ({
  ProfilePage: LoadingScreen,
  SecurityPage: () => <h1>Security</h1>,
}));

describe.each([
  ["unavailable", "Something went wrong"],
  ["not_found", "Not found"],
] as const)("a screen that failed with %s", (code, title) => {
  const start = async () => {
    const api = mockApi({
      "GET /api/session": () => signedIn(),
      "GET /api/workspaces/{workspace_id}": () => apiFailure(code),
    });
    const app = renderApp("/account/profile");
    await screen.findByRole("heading", { name: title });
    // The shell around it says whose screen it is.
    expect(screen.queryByRole("img", { name: "Zettel" })).not.toBeInTheDocument();
    api.mock({ "GET /api/workspaces/{workspace_id}": () => aWorkspace() });
    return app;
  };

  it("loads again when someone comes back to it", async () => {
    const { router } = await start();
    await act(() => router.navigate({ to: "/account/security" }));
    await screen.findByRole("heading", { name: "Security" });
    await act(() => router.navigate({ to: "/account/profile" }));
    expect(await screen.findByRole("heading", { name: "Loaded Family" })).toBeInTheDocument();
  });

  it("loads again when asked to", async () => {
    await start();
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { name: "Loaded Family" })).toBeInTheDocument();
  });
});

it("a workspace that was not there is looked for again when asked to", async () => {
  const api = mockApi({ "GET /api/session": () => signedIn({ workspaces: [] }) });
  renderApp("/w/family");
  await screen.findByRole("heading", { name: "Not found" });
  api.mock({ "GET /api/session": () => signedIn() });
  await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
});

it("an address that means nothing has the icon of the app, since nothing else is on the screen", async () => {
  mockApi({ "GET /api/session": () => signedIn() });
  renderApp("/nowhere");
  await screen.findByRole("heading", { name: "Not found" });
  expect(screen.getByRole("img", { name: "Zettel" })).toBeInTheDocument();
  expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
});
