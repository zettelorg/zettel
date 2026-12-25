import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Button } from "./Button";
import { Popover, PopoverClose } from "./Popover";
import { dismissToast, showToast, Toaster } from "./Toast";
import { Tooltip } from "./Tooltip";

describe("Popover", () => {
  function SharePopover() {
    return (
      <Popover title="Public link" trigger={<Button>Share settings</Button>}>
        <p>Anyone with the link can read this page.</p>
        <PopoverClose>
          <Button>Done</Button>
        </PopoverClose>
      </Popover>
    );
  }

  it("opens from its trigger as a named dialog and moves focus into it", async () => {
    const user = userEvent.setup();
    render(<SharePopover />);

    await user.click(screen.getByRole("button", { name: "Share settings" }));

    const popover = await screen.findByRole("dialog", { name: "Public link" });
    await waitFor(() => {
      expect(popover.contains(document.activeElement)).toBe(true);
    });
  });

  it("closes on Escape and gives focus back to the trigger", async () => {
    const user = userEvent.setup();
    render(<SharePopover />);
    await user.click(screen.getByRole("button", { name: "Share settings" }));
    await screen.findByRole("dialog");

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Share settings" })).toHaveFocus();
    });
  });

  it("closes from a button inside it and on a click outside", async () => {
    const user = userEvent.setup();
    render(<SharePopover />);
    const open = screen.getByRole("button", { name: "Share settings" });

    await user.click(open);
    await user.click(await screen.findByRole("button", { name: "Done" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    await user.click(open);
    await screen.findByRole("dialog");
    await user.click(document.body);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });
});

describe("Tooltip", () => {
  it("shows on keyboard focus and hides on Escape", async () => {
    const user = userEvent.setup();
    render(
      <Tooltip content="Search" shortcut="Ctrl K">
        <Button>Find</Button>
      </Tooltip>,
    );
    expect(screen.queryByText("Search")).not.toBeInTheDocument();

    await user.tab();

    expect(await screen.findByText("Search")).toBeInTheDocument();
    expect(screen.getByText("Ctrl K")).toBeInTheDocument();

    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByText("Search")).not.toBeInTheDocument();
    });
  });

  it("leaves the trigger's own name alone", () => {
    render(
      <Tooltip content="Search the workspace">
        <Button>Find</Button>
      </Tooltip>,
    );
    expect(screen.getByRole("button", { name: "Find" })).toBeInTheDocument();
  });
});

describe("Toast", () => {
  afterEach(() => {
    act(() => {
      dismissToast();
    });
  });

  it("shows a toast raised from outside React", async () => {
    render(<Toaster />);

    act(() => {
      showToast({ title: "Link copied", description: "Paste it anywhere." });
    });

    expect(await screen.findByText("Link copied")).toBeInTheDocument();
    expect(screen.getByText("Paste it anywhere.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Undo" })).not.toBeInTheDocument();
  });

  it("runs its action", async () => {
    const user = userEvent.setup();
    const onUndo = vi.fn();
    render(<Toaster />);
    act(() => {
      showToast({ title: "Page moved to Trash", action: { label: "Undo", onClick: onUndo } });
    });

    await user.click(await screen.findByRole("button", { name: "Undo" }));

    expect(onUndo).toHaveBeenCalledOnce();
  });

  it("leaves when dismissed with its button", async () => {
    const user = userEvent.setup();
    render(<Toaster />);
    act(() => {
      showToast({ title: "Link copied", timeout: 0 });
    });

    // The button is exposed once the pointer or focus is on the toasts.
    await user.hover(await screen.findByText("Link copied"));
    await user.click(await screen.findByRole("button", { name: "Dismiss" }));

    await waitFor(() => {
      expect(screen.queryByText("Link copied")).not.toBeInTheDocument();
    });
  });

  it("interrupts a screen reader for a danger toast", async () => {
    render(<Toaster />);

    act(() => {
      showToast({ title: "Could not save", tone: "danger", timeout: 0 });
    });

    expect(await screen.findByRole("alert")).toHaveTextContent("Could not save");
  });

  it("can be dismissed by id", async () => {
    render(<Toaster />);
    let id = "";
    act(() => {
      id = showToast({ title: "Importing", timeout: 0 });
    });
    expect(await screen.findByText("Importing")).toBeInTheDocument();

    act(() => {
      dismissToast(id);
    });

    await waitFor(() => {
      expect(screen.queryByText("Importing")).not.toBeInTheDocument();
    });
  });
});
