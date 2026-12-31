import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { PanelSlot } from "@/app/panel-slot";
import { SidebarSlot } from "@/app/sidebar-slot";
import { TopbarSlot } from "@/app/topbar-slot";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { apiFailure, mockApi } from "@/test/api-mock";
import { setMediaQuery } from "@/test/dom";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { takeRouteErrors } from "@/test/route-errors";
import { passwordOnly } from "@/test/sign-in";

/** A screen that draws in the shell, as the tree and a page will. It counts clicks to show its state. */
function ScreenWithSlots() {
  const [clicks, setClicks] = useState(0);
  const [notes, setNotes] = useState(false);
  return (
    <>
      <TopbarSlot>
        <nav aria-label="Breadcrumb">General / Budget</nav>
      </TopbarSlot>
      <SidebarSlot place="actions">
        <button onClick={() => setClicks(clicks + 1)}>New page</button>
      </SidebarSlot>
      <SidebarSlot place="tree">
        <p>pages made: {clicks}</p>
      </SidebarSlot>
      <h1>Budget</h1>
      <button onClick={() => setNotes(!notes)}>Notes</button>
      {notes && (
        <PanelSlot label="Notes">
          <p>notes on pages: {clicks}</p>
        </PanelSlot>
      )}
    </>
  );
}

function BrokenScreen(): never {
  throw new Error("this screen is broken");
}

// Each in a module with one screen: two screens of one mocked module, loaded at the same moment,
// do not both get the mock.
vi.mock("@/features/page", () => ({ PageScreen: ScreenWithSlots }));
// Its own tests are beside it: here it is only somebody else who wants the panel.
vi.mock("@/features/assistant", () => ({
  Assistant: ({ open, onClose }: { open: boolean; onClose: () => void }) =>
    open && (
      <PanelSlot label="Assistant" onCovered={onClose}>
        <p>ask</p>
      </PanelSlot>
    ),
}));
vi.mock("@/features/trash", () => ({ TrashPage: BrokenScreen }));

const openIn = async (path: string) => {
  mockApi({
    "GET /api/session": () => signedIn(),
    // The route of a page asks for the page ahead of its screen, whatever the screen is.
    "GET /api/workspaces/{workspace_id}/pages/{page_id}": () => apiFailure("not_found"),
  });
  const app = renderApp(`/w/family/${path}`);
  // Not "main": the loading screen has one too, before the shell is there.
  await screen.findByRole("link", { name: "Skip to content" });
  return { ...app, user: userEvent.setup() };
};
const openPage = () => openIn("p/budget-0190000000007000800000000000000a");

describe("what a screen draws in the shell", () => {
  it("shows in the top bar and in the sidebar, and stays the screen's own", async () => {
    const { user } = await openPage();
    const banner = within(screen.getByRole("banner"));
    expect(await banner.findByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "General / Budget",
    );
    const sidebar = within(screen.getByRole("complementary", { name: "Workspace" }));
    await user.click(await sidebar.findByRole("button", { name: "New page" }));
    expect(sidebar.getByText("pages made: 1")).toBeInTheDocument();
    // The screen itself is in the main area, and what it put elsewhere is not.
    const main = within(screen.getByRole("main"));
    expect(main.getByRole("heading", { name: "Budget" })).toBeInTheDocument();
    expect(main.queryByText(/pages made/)).not.toBeInTheDocument();
  });

  it("keeps its state when the sidebar becomes a drawer and is opened there", async () => {
    const { user } = await openPage();
    const sidebar = within(screen.getByRole("complementary", { name: "Workspace" }));
    await user.click(await sidebar.findByRole("button", { name: "New page" }));

    setMediaQuery(NARROW_QUERY, true);
    await waitFor(() => expect(screen.queryByText(/pages made/)).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    const drawer = within(await screen.findByRole("dialog", { name: "Workspace" }));
    expect(await drawer.findByText("pages made: 1")).toBeInTheDocument();
  });

  it("has a panel beside it for as long as it asks for one, under the name it gives", async () => {
    const { user } = await openPage();
    const sidebar = within(screen.getByRole("complementary", { name: "Workspace" }));
    await user.click(await sidebar.findByRole("button", { name: "New page" }));
    expect(screen.queryByRole("complementary", { name: "Notes" })).not.toBeInTheDocument();
    const main = within(screen.getByRole("main"));
    await user.click(main.getByRole("button", { name: "Notes" }));
    const panel = await screen.findByRole("complementary", { name: "Notes" });
    // What is in it is the screen's own, and not in the main area.
    expect(await within(panel).findByText("notes on pages: 1")).toBeInTheDocument();
    expect(main.queryByText(/notes on pages/)).not.toBeInTheDocument();
    await user.click(main.getByRole("button", { name: "Notes" }));
    await waitFor(() =>
      expect(screen.queryByRole("complementary", { name: "Notes" })).not.toBeInTheDocument(),
    );
  });

  it("shows the panel that was asked for last, and the one before it once that is gone", async () => {
    const { user } = await openPage();
    const notes = () => screen.queryByRole("complementary", { name: "Notes" });
    const assistant = () => screen.queryByRole("complementary", { name: "Assistant" });
    const row = await screen.findByRole("button", { name: "Ask the assistant" });
    await user.click(await screen.findByRole("button", { name: "Notes" }));
    await waitFor(() => expect(notes()).toBeInTheDocument());
    await user.click(row);
    await waitFor(() => expect(assistant()).toBeInTheDocument());
    expect(notes()).not.toBeInTheDocument();
    await user.click(row);
    await waitFor(() => expect(notes()).toBeInTheDocument());

    // The other way round the assistant is closed, as its row says.
    await user.click(screen.getByRole("button", { name: "Notes" }));
    await user.click(row);
    await waitFor(() => expect(assistant()).toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Notes" }));
    await waitFor(() => expect(notes()).toBeInTheDocument());
    expect(assistant()).not.toBeInTheDocument();
    await waitFor(() => expect(row).toHaveAttribute("aria-pressed", "false"));
  });

  it("is gone with the screen", async () => {
    const { router, user } = await openPage();
    await screen.findByRole("navigation", { name: "Breadcrumb" });
    await user.click(screen.getByRole("button", { name: "Notes" }));
    await screen.findByRole("complementary", { name: "Notes" });
    await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    await waitFor(() =>
      expect(screen.queryByRole("navigation", { name: "Breadcrumb" })).not.toBeInTheDocument(),
    );
    expect(screen.queryByText(/pages made/)).not.toBeInTheDocument();
    await waitFor(() =>
      expect(screen.queryByRole("complementary", { name: "Notes" })).not.toBeInTheDocument(),
    );
  });

  it("is nothing outside the shell", async () => {
    mockApi({
      "GET /api/session": () => ({ state: "anonymous" }),
      "GET /api/auth/methods": passwordOnly,
      // A page of the test before may still be asked for, by a piece of code that came late.
      "GET /api/workspaces/{workspace_id}/pages/{page_id}": () => apiFailure("not_found"),
    });
    const { container } = renderApp("/login");
    await screen.findByRole("heading", { name: "Sign in" });
    expect(container).not.toHaveTextContent("Breadcrumb");
  });
});

it("a screen that throws is replaced in the main area, and the shell stays", async () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  await openIn("trash");
  const main = within(screen.getByRole("main"));
  expect(
    await main.findByRole("heading", { level: 1, name: "Something went wrong" }),
  ).toBeInTheDocument();
  expect(screen.getByRole("complementary", { name: "Workspace" })).toBeInTheDocument();
  expect(screen.getAllByRole("main")).toHaveLength(1);
  // The route has caught what the screen threw, and nothing else.
  const caught = takeRouteErrors().map((thrown) => thrown.split("\n", 1)[0]);
  expect(new Set(caught)).toEqual(new Set(["Error: this screen is broken"]));
});
