import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { quickOpen } from "@/lib/quick-open";
import { mockApi } from "@/test/api-mock";
import { listOf } from "@/test/lists";
import { aNode, aPart } from "@/test/pages";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { mockSockets } from "@/test/socket-mock";
import { addressOf, aPage, engineering, mine, openApp, P, W } from "@/test/workspace";

import { signInPrompt } from "./sign-in-prompt";

const box = () => screen.findByRole("combobox", { name: "Find a page" });

describe("on the account's page, which is in no workspace", () => {
  const diary = aNode(1, { title: "Diary" });

  /** The account's page, on a server that has the workspace she used last. */
  async function onProfile() {
    const sockets = mockSockets();
    const api = mockApi({
      "GET /api/session": () => signedIn(),
      [`GET ${W}/tree`]: () => aPart([diary]),
      [`GET ${W}/spaces`]: () => listOf([engineering, mine]),
      [`GET ${W}/favorites`]: () => listOf([]),
      [`GET ${W}/recent`]: () =>
        listOf([{ page_id: diary.id, visited_at: diary.updated_at, score_milli: 1000 }]),
      [`GET ${P}/{page_id}`]: () => aPage(diary),
      [`PUT ${P}/{page_id}/visit`]: () => null,
    });
    const app = renderApp("/account/profile");
    const name = await screen.findByLabelText("Name");
    /** The workspace's connection, which only the switcher opens out here. */
    const connect = async () => {
      await waitFor(() => expect(sockets).toHaveLength(1));
      sockets[0]?.accept();
      sockets[0]?.deliver({ type: "ready" });
    };
    return { ...app, api, sockets, name, connect, user: userEvent.setup() };
  }

  it("asks nothing of the workspace until the key is pressed", async () => {
    const { api, sockets } = await onProfile();
    expect(sockets).toHaveLength(0);
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(0);
  });

  it("opens over the page, which keeps its place and what was typed into it", async () => {
    const { user, router, name, connect } = await onProfile();
    await user.type(name, " Lima");
    await user.keyboard("{Control>}k{/Control}");
    expect(await box()).toHaveFocus();
    await connect();
    expect(await screen.findByRole("option", { name: /Diary/ })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/account/profile");

    await user.keyboard("{Escape}");
    await waitFor(() => expect(name).toHaveFocus());
    expect(name).toHaveValue("Ana Lima");
    expect(router.state.location.pathname).toBe("/account/profile");
  });

  it("goes to the workspace used last only once a page is chosen there", async () => {
    const { user, router, connect } = await onProfile();
    await user.keyboard("{Control>}k{/Control}");
    await connect();
    await screen.findByRole("option", { name: /Diary/ });
    await user.keyboard("{Enter}");
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(diary)));
    // The focus is the new screen's, and not left where the palette was.
    await waitFor(() => expect(document.activeElement).not.toBe(document.body));
    expect(screen.queryByRole("combobox", { name: "Find a page" })).not.toBeInTheDocument();
  });

  it("has nothing to find for somebody who is in no workspace", async () => {
    mockApi({ "GET /api/session": () => signedIn({ workspaces: [] }) });
    renderApp("/account/profile");
    const user = userEvent.setup();
    await screen.findByLabelText("Name");
    await user.keyboard("{Control>}k{/Control}");
    await waitFor(() => expect(quickOpen.get().open).toBe(false));
    expect(screen.queryByRole("combobox", { name: "Find a page" })).not.toBeInTheDocument();
  });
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
