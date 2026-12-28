import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { INSTALLED_QUERY } from "@/lib/installed";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { readStored, writeStored } from "@/lib/storage";
import { mockApi } from "@/test/api-mock";
import { setMediaQuery } from "@/test/dom";
import { aPerson, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { emptySettings } from "@/test/settings";
import { emptySharing } from "@/test/sharing";
import { passwordOnly } from "@/test/sign-in";

import { claimBrowser } from "../erase";

async function open(path = "/w/family") {
  mockApi({
    ...emptySettings,
    ...emptySharing,
    "GET /api/auth/methods": passwordOnly,
    "GET /api/session": () => signedIn(),
  });
  const app = renderApp(path);
  await screen.findByRole("link", { name: "Skip to content" });
  return { ...app, user: userEvent.setup() };
}

const topBar = () => within(screen.getByRole("banner"));
const heading = (name: string) => screen.findByRole("heading", { level: 1, name });

describe("back and forward in the top bar", () => {
  it("are not there in a browser, which has its own", async () => {
    await open();
    await heading("Family");
    expect(topBar().queryByRole("button", { name: "Back" })).not.toBeInTheDocument();
    expect(topBar().queryByRole("button", { name: "Forward" })).not.toBeInTheDocument();
  });

  it("go through the screens of the installed app, and back is off on the first one", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    const { user, router } = await open();
    await heading("Family");
    const back = topBar().getByRole("button", { name: "Back" });
    expect(back).toBeDisabled();

    await act(() => router.navigate({ to: "/account/profile" }));
    await heading("Profile");
    expect(back).toBeEnabled();
    await user.click(back);
    await heading("Family");
    expect(back).toBeDisabled();

    await user.click(topBar().getByRole("button", { name: "Forward" }));
    await heading("Profile");
  });

  it("are off where the browser says that there is nothing that way", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    vi.stubGlobal("navigation", { canGoBack: true, canGoForward: false });
    await open();
    await heading("Family");
    expect(topBar().getByRole("button", { name: "Back" })).toBeEnabled();
    expect(topBar().getByRole("button", { name: "Forward" })).toBeDisabled();
  });

  it("are the first thing in the drawer where the sidebar is one, and close it when they are used", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    setMediaQuery(NARROW_QUERY, true);
    const { user, router } = await open();
    await heading("Family");
    const bar = topBar();
    await act(() => router.navigate({ to: "/account/profile" }));
    await heading("Profile");
    // The top bar of a phone has no room for them beside what a page puts there.
    expect(bar.queryByRole("button", { name: "Back" })).not.toBeInTheDocument();

    await user.click(bar.getByRole("button", { name: "Open sidebar" }));
    const drawer = within(await screen.findByRole("dialog", { name: "Workspace" }));
    const [first] = drawer.getAllByRole("button");
    expect(first).toHaveAccessibleName("Back");
    await user.click(drawer.getByRole("button", { name: "Back" }));
    await heading("Family");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Workspace" })).not.toBeInTheDocument();
    });
  });

  it("appear when the window becomes the installed app's", async () => {
    await open();
    await heading("Family");
    act(() => {
      setMediaQuery(INSTALLED_QUERY, true);
    });
    expect(topBar().getByRole("button", { name: "Back" })).toBeInTheDocument();
  });
});

describe("the place that the installed app opens at", () => {
  it("is the screen that was shown last, and nothing is kept in a browser", async () => {
    const { router } = await open();
    await heading("Family");
    expect(readStored("last-place")).toBeNull();

    act(() => {
      setMediaQuery(INSTALLED_QUERY, true);
    });
    await act(() => router.navigate({ to: "/account/profile" }));
    await heading("Profile");
    await waitFor(() => expect(readStored("last-place")).toBe("/account/profile"));
  });

  it("is where the icon leads, which opens the start", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    // What an earlier visit of this person left. What somebody else left is erased before anything reads it.
    await claimBrowser(aPerson());
    writeStored("last-place", "/account/profile");
    const { router } = await open("/");
    await heading("Profile");
    expect(router.state.location.pathname).toBe("/account/profile");
  });

  it("is not where the start leads once the app is under way", async () => {
    setMediaQuery(INSTALLED_QUERY, true);
    const { router } = await open("/account/profile");
    await heading("Profile");
    // As "Go to the start page" does on a screen that failed, which would be this place itself.
    await act(() => router.navigate({ to: "/" }));
    await heading("Family");
    expect(router.state.location.pathname).toBe("/w/family");
  });
});
