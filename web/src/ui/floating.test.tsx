import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Button } from "./Button";
import { Dialog, DialogClose } from "./Dialog";
import { Menu, MenuItem } from "./Menu";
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

  it("is named by its label when it has no heading", async () => {
    const user = userEvent.setup();
    render(
      <Popover aria-label="Pick a colour" trigger={<Button>Colour</Button>}>
        <p>Swatches</p>
      </Popover>,
    );

    await user.click(screen.getByRole("button", { name: "Colour" }));

    expect(await screen.findByRole("dialog", { name: "Pick a colour" })).toBeInTheDocument();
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

  it("can be the trigger of a menu: both get the button, and so does a ref", async () => {
    const user = userEvent.setup();
    const ref = createRef<HTMLButtonElement>();
    render(
      <Menu
        trigger={
          <Tooltip content="More actions">
            <Button ref={ref}>More</Button>
          </Tooltip>
        }
      >
        <MenuItem>Rename</MenuItem>
      </Menu>,
    );
    const button = screen.getByRole("button", { name: "More" });
    expect(ref.current).toBe(button);
    expect(button).toHaveAttribute("aria-haspopup", "menu");

    await user.tab();
    expect(await screen.findByText("More actions")).toBeInTheDocument();

    await user.keyboard("{Enter}");
    expect(await screen.findByRole("menuitem", { name: "Rename" })).toBeInTheDocument();
    expect(button).toHaveAttribute("aria-expanded", "true");
  });

  it("can be the trigger of a dialog", async () => {
    const user = userEvent.setup();
    render(
      <Dialog
        title="Rename workspace"
        trigger={
          <Tooltip content="Change the name">
            <Button>Rename</Button>
          </Tooltip>
        }
      />,
    );

    await user.hover(screen.getByRole("button", { name: "Rename" }));
    expect(await screen.findByText("Change the name")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Rename" }));
    expect(await screen.findByRole("dialog", { name: "Rename workspace" })).toBeInTheDocument();
  });

  it.each([
    [
      "around",
      <Tooltip key="around" content="Discard the draft">
        <DialogClose>
          <Button>Discard</Button>
        </DialogClose>
      </Tooltip>,
    ],
    [
      "inside",
      <DialogClose key="inside">
        <Tooltip content="Discard the draft">
          <Button>Discard</Button>
        </Tooltip>
      </DialogClose>,
    ],
  ])("works %s a button that closes a dialog", async (_where, footer) => {
    const onOpenChange = vi.fn<(open: boolean) => void>();
    const user = userEvent.setup();
    render(<Dialog title="New page" open onOpenChange={onOpenChange} footer={footer} />);
    const discard = await screen.findByRole("button", { name: "Discard" });

    await user.hover(discard);
    expect(await screen.findByText("Discard the draft")).toBeInTheDocument();

    await user.click(discard);
    expect(onOpenChange).toHaveBeenCalledExactlyOnceWith(false);
  });

  it.each([
    [
      "a menu",
      <Tooltip key="menu" content="More actions">
        <Menu trigger={<Button>More</Button>}>
          <MenuItem>Rename</MenuItem>
        </Menu>
      </Tooltip>,
      "menuitem",
    ],
    [
      "a dialog",
      <Tooltip key="dialog" content="More actions">
        <Dialog title="Rename workspace" trigger={<Button>More</Button>} />
      </Tooltip>,
      "dialog",
    ],
    [
      "a popover",
      <Tooltip key="popover" content="More actions">
        <Popover title="Public link" trigger={<Button>More</Button>}>
          Anyone with the link.
        </Popover>
      </Tooltip>,
      "dialog",
    ],
  ])("put around %s goes on its trigger, which still opens it", async (_what, ui, opened) => {
    const user = userEvent.setup();
    render(ui);
    const button = screen.getByRole("button", { name: "More" });

    await user.hover(button);
    expect(await screen.findByText("More actions")).toBeInTheDocument();

    await user.click(button);
    expect(await screen.findByRole(opened)).toBeInTheDocument();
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

  it("runs its action once when it is clicked twice before the toast has gone", async () => {
    const onUndo = vi.fn();
    render(<Toaster />);
    act(() => {
      showToast({
        title: "Page moved to Trash",
        timeout: 0,
        action: { label: "Undo", onClick: onUndo },
      });
    });
    const undo = await screen.findByRole("button", { name: "Undo" });

    // Two clicks with nothing in between: the toast is still in the page for the second.
    fireEvent.click(undo);
    fireEvent.click(undo);

    expect(onUndo).toHaveBeenCalledOnce();
  });

  it("closes once its action has run, so the action cannot run twice", async () => {
    const user = userEvent.setup();
    const onUndo = vi.fn();
    render(<Toaster />);
    act(() => {
      showToast({
        title: "Page moved to Trash",
        timeout: 0,
        action: { label: "Undo", onClick: onUndo },
      });
    });

    await user.click(await screen.findByRole("button", { name: "Undo" }));

    await waitFor(() => {
      expect(screen.queryByText("Page moved to Trash")).not.toBeInTheDocument();
    });
    expect(screen.queryByRole("button", { name: "Undo" })).not.toBeInTheDocument();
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
