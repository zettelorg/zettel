import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { quickOpen } from "@/lib/quick-open";
import { mockApi } from "@/test/api-mock";
import { aNode } from "@/test/pages";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { openApp, W } from "@/test/workspace";

import { signInPrompt } from "./sign-in-prompt";

const box = () => screen.findByRole("combobox", { name: "Find a page" });

it("opens the switcher in the workspace used last when its key is pressed on the account's page", async () => {
  mockApi({ "GET /api/session": () => signedIn() });
  const { router } = renderApp("/account/profile");
  const user = userEvent.setup();
  await screen.findByRole("heading", { level: 1, name: "Profile" });
  await user.keyboard("{Control>}k{/Control}");
  await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
  expect(await box()).toBeInTheDocument();
  // The heading of the screen arrived at takes focus after a navigation, but not from a dialog.
  const arrived = await screen.findByRole("heading", { level: 1, hidden: true });
  expect(arrived).not.toHaveTextContent("Profile");
  expect(await box()).toHaveFocus();
});

it("remembers a press that came before the workspace's screens were drawn", async () => {
  quickOpen.open();
  await openApp({ pages: [aNode(1)] });
  expect(await box()).toBeInTheDocument();
});

it("has no switcher once the server has said that the session is over", async () => {
  const { user, api } = await openApp({ pages: [aNode(1)] });
  const search = await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
  await waitFor(() => expect(api.calls(`GET ${W}/tree`)).not.toHaveLength(0));
  // A request was refused for want of a session, and the dialog that asks to sign in was put away.
  act(() => {
    signInPrompt.open();
    signInPrompt.close();
  });
  await user.keyboard("{Control>}k{/Control}");
  await user.click(search);
  expect(search).toBeDisabled();
  expect(screen.queryByRole("combobox", { name: "Find a page" })).not.toBeInTheDocument();
  expect(quickOpen.get().open).toBe(false);

  // The same person signs in again, and it is there again.
  act(() => signInPrompt.signedIn());
  await user.keyboard("{Control>}k{/Control}");
  expect(await box()).toBeInTheDocument();
});

it("closes an open switcher when the session ends under it", async () => {
  const { user } = await openApp({ pages: [aNode(1)] });
  await screen.findByRole("button", { name: /^Search ?Ctrl K$/ });
  await user.keyboard("{Control>}k{/Control}");
  await box();
  act(() => signInPrompt.open());
  await waitFor(() =>
    expect(screen.queryByRole("combobox", { name: "Find a page" })).not.toBeInTheDocument(),
  );
  act(() => signInPrompt.signedIn());
});
