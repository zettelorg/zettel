import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { NARROW_QUERY } from "../lib/useMediaQuery";
import { setMediaQuery } from "../test/dom";
import { AppShell, useAppShell } from "./AppShell";

function PageLink() {
  const { sidebarIsDrawer, closeSidebar } = useAppShell();
  return (
    <button type="button" onClick={closeSidebar}>
      {sidebarIsDrawer ? "Weekly notes (drawer)" : "Weekly notes"}
    </button>
  );
}

/** A shell whose panel is opened from the top bar and closed from inside, as comments are. */
function ShellWithComments({ keepOpener = true }: { keepOpener?: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <AppShell
      sidebar={<p>Pages</p>}
      topBar={
        (keepOpener || !open) && (
          <button type="button" onClick={() => setOpen(true)}>
            Comments
          </button>
        )
      }
      panel={
        open ? (
          <button type="button" onClick={() => setOpen(false)}>
            Close comments
          </button>
        ) : undefined
      }
      panelLabel="Comments"
    >
      <input aria-label="Title" />
    </AppShell>
  );
}

function Shell({ panel = false }: { panel?: boolean }) {
  return (
    <AppShell
      sidebar={<PageLink />}
      topBar={<span>Release checklist</span>}
      panel={panel ? <p>Two open threads</p> : undefined}
      panelLabel="Comments"
    >
      <input aria-label="Title" defaultValue="Draft" />
    </AppShell>
  );
}

describe("AppShell", () => {
  it("lays out the sidebar, top bar, main area and panel as landmarks", () => {
    render(<Shell panel />);

    const sidebar = screen.getByRole("complementary", { name: "Sidebar" });
    expect(within(sidebar).getByRole("button", { name: "Weekly notes" })).toBeInTheDocument();
    expect(screen.getByRole("banner")).toHaveTextContent("Release checklist");
    expect(within(screen.getByRole("main")).getByRole("textbox", { name: "Title" })).toBeVisible();
    expect(screen.getByRole("complementary", { name: "Comments" })).toHaveTextContent(
      "Two open threads",
    );
    // The handle is part of the sidebar: nothing on the page is outside every landmark.
    expect(within(sidebar).getByRole("slider", { name: "Resize sidebar" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open sidebar" })).not.toBeInTheDocument();
  });

  it("has no panel landmark without a panel", () => {
    render(<Shell />);
    expect(screen.queryByRole("complementary", { name: "Comments" })).not.toBeInTheDocument();
  });

  it("returns focus to the opener when the panel is closed from inside", async () => {
    const user = userEvent.setup();
    render(<ShellWithComments />);
    await user.click(screen.getByRole("button", { name: "Comments" }));

    await user.click(screen.getByRole("button", { name: "Close comments" }));

    expect(screen.queryByRole("complementary", { name: "Comments" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Comments" })).toHaveFocus();
  });

  it("returns focus to the main area when the opener is gone", async () => {
    const user = userEvent.setup();
    render(<ShellWithComments keepOpener={false} />);
    await user.click(screen.getByRole("button", { name: "Comments" }));

    await user.click(screen.getByRole("button", { name: "Close comments" }));

    expect(screen.getByRole("main")).toHaveFocus();
  });

  it("leaves focus alone when the panel closes while focus is elsewhere", async () => {
    const user = userEvent.setup();
    function Shell2() {
      const [open, setOpen] = useState(true);
      return (
        <AppShell
          sidebar={<p>Pages</p>}
          topBar={
            <button type="button" onClick={() => setOpen(false)}>
              Hide comments
            </button>
          }
          panel={open ? <button type="button">Reply</button> : undefined}
        >
          <input aria-label="Title" />
        </AppShell>
      );
    }
    render(<Shell2 />);
    await user.click(screen.getByRole("button", { name: "Reply" }));

    await user.click(screen.getByRole("button", { name: "Hide comments" }));

    expect(screen.getByRole("button", { name: "Hide comments" })).toHaveFocus();
  });

  it("offers a skip link to the main area as the first stop", async () => {
    const user = userEvent.setup();
    render(<Shell />);

    await user.tab();

    const skip = screen.getByRole("link", { name: "Skip to content" });
    expect(skip).toHaveFocus();
    expect(skip).toHaveAttribute("href", `#${screen.getByRole("main").id}`);
  });

  it("turns the sidebar into a drawer on a narrow screen", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const user = userEvent.setup();
    render(<Shell />);
    expect(screen.queryByRole("complementary", { name: "Sidebar" })).not.toBeInTheDocument();
    expect(screen.queryByRole("slider")).not.toBeInTheDocument();
    expect(screen.queryByText("Weekly notes (drawer)")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open sidebar" }));

    const drawer = await screen.findByRole("dialog", { name: "Sidebar" });
    expect(within(drawer).getByRole("button", { name: "Weekly notes (drawer)" })).toBeVisible();
    await waitFor(() => {
      expect(drawer.contains(document.activeElement)).toBe(true);
    });
  });

  it("closes the drawer on Escape and gives focus back to its button", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const user = userEvent.setup();
    render(<Shell />);
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    await screen.findByRole("dialog");

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Open sidebar" })).toHaveFocus();
    });
  });

  it("lets the sidebar's content close the drawer, as after choosing a page", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const user = userEvent.setup();
    render(<Shell />);
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));

    await user.click(await screen.findByRole("button", { name: "Weekly notes (drawer)" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  it("does not reopen the drawer after the window was widened and narrowed again", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const user = userEvent.setup();
    render(<Shell />);
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    await screen.findByRole("dialog");

    act(() => {
      setMediaQuery(NARROW_QUERY, false);
    });
    expect(screen.getByRole("complementary", { name: "Sidebar" })).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    act(() => {
      setMediaQuery(NARROW_QUERY, true);
    });

    expect(screen.getByRole("button", { name: "Open sidebar" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("reports nothing on widening when the drawer was never open", () => {
    setMediaQuery(NARROW_QUERY, true);
    const onChange = vi.fn<(open: boolean) => void>();
    render(
      <AppShell sidebar={<p>Pages</p>} topBar={null} onSidebarOpenChange={onChange}>
        Page
      </AppShell>,
    );

    act(() => {
      setMediaQuery(NARROW_QUERY, false);
    });
    act(() => {
      setMediaQuery(NARROW_QUERY, true);
    });

    expect(onChange).not.toHaveBeenCalled();
  });

  it("tells the owner of a controlled drawer to close it on widening", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const onChange = vi.fn<(open: boolean) => void>();
    function Controlled() {
      const [open, setOpen] = useState(true);
      return (
        <AppShell
          sidebar={<p>Pages</p>}
          topBar={null}
          sidebarOpen={open}
          onSidebarOpenChange={(next) => {
            onChange(next);
            setOpen(next);
          }}
        >
          Page
        </AppShell>
      );
    }
    render(<Controlled />);
    await screen.findByRole("dialog", { name: "Sidebar" });

    act(() => {
      setMediaQuery(NARROW_QUERY, false);
    });
    act(() => {
      setMediaQuery(NARROW_QUERY, true);
    });

    expect(onChange).toHaveBeenLastCalledWith(false);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  it("keeps the main area mounted when the window crosses the narrow width", async () => {
    const user = userEvent.setup();
    render(<Shell />);
    const title = screen.getByRole("textbox", { name: "Title" });
    await user.type(title, " two");

    act(() => {
      setMediaQuery(NARROW_QUERY, true);
    });

    expect(screen.getByRole("button", { name: "Open sidebar" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Title" })).toBe(title);
    expect(title).toHaveValue("Draft two");
  });
});
