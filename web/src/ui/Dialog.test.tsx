import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { AlertDialog } from "./AlertDialog";
import { Button } from "./Button";
import { Dialog, DialogClose } from "./Dialog";
import { TextField } from "./TextField";

function RenameDialog({ onOpenChange }: { onOpenChange?: (open: boolean) => void }) {
  return (
    <Dialog
      title="Rename workspace"
      description="Members see the new name at once."
      trigger={<Button>Rename</Button>}
      {...(onOpenChange && { onOpenChange })}
      footer={
        <DialogClose>
          <Button>Cancel</Button>
        </DialogClose>
      }
    >
      <TextField label="Name" defaultValue="Fernhill" />
    </Dialog>
  );
}

async function openRename() {
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Rename" }));
  return { user, dialog: await screen.findByRole("dialog", { name: "Rename workspace" }) };
}

describe("Dialog", () => {
  it("opens from its trigger, named and described, with focus on the content", async () => {
    render(<RenameDialog />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    const { dialog } = await openRename();

    expect(dialog).toHaveAccessibleDescription("Members see the new name at once.");
    await waitFor(() => {
      expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();
    });
  });

  it("keeps focus inside while Tab and Shift+Tab go round", async () => {
    render(<RenameDialog />);
    const { user, dialog } = await openRename();
    await waitFor(() => {
      expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();
    });

    await user.tab();
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await user.tab();
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveFocus();

    await user.tab({ shift: true });
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
  });

  it("closes on Escape and gives focus back to the trigger", async () => {
    const onOpenChange = vi.fn<(open: boolean) => void>();
    render(<RenameDialog onOpenChange={onOpenChange} />);
    const { user } = await openRename();

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(onOpenChange.mock.calls.map(([open]) => open)).toEqual([true, false]);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Rename" })).toHaveFocus();
    });
  });

  it.each(["Close", "Cancel"])("closes from its %s button", async (name) => {
    render(<RenameDialog />);
    const { user } = await openRename();

    await user.click(screen.getByRole("button", { name }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });

  it("hides the page behind it from screen readers", async () => {
    render(
      <>
        <p>Behind</p>
        <RenameDialog />
      </>,
    );
    await openRename();

    expect(screen.queryByRole("button", { name: "Rename" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Rename", hidden: true })).toBeInTheDocument();
  });

  it("can be controlled without a trigger", async () => {
    function Controlled() {
      const [open, setOpen] = useState(true);
      return <Dialog title="Welcome" open={open} onOpenChange={setOpen} />;
    }
    const user = userEvent.setup();
    render(<Controlled />);
    expect(await screen.findByRole("dialog", { name: "Welcome" })).toBeInTheDocument();

    await user.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });
});

function DeleteDialog({ onConfirm }: { onConfirm: () => void }) {
  return (
    <AlertDialog
      title="Delete 3 pages?"
      description="They move to Trash."
      confirmLabel="Delete"
      tone="danger"
      onConfirm={onConfirm}
      trigger={<Button>Delete pages</Button>}
    />
  );
}

async function openDelete() {
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Delete pages" }));
  return { user, dialog: await screen.findByRole("alertdialog", { name: "Delete 3 pages?" }) };
}

describe("AlertDialog", () => {
  it("starts with focus on Cancel, the choice that loses nothing", async () => {
    render(<DeleteDialog onConfirm={vi.fn()} />);
    const { dialog } = await openDelete();

    expect(dialog).toHaveAccessibleDescription("They move to Trash.");
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    });
  });

  it("confirms only from its confirm button", async () => {
    const onConfirm = vi.fn();
    render(<DeleteDialog onConfirm={onConfirm} />);
    const { user } = await openDelete();

    await user.click(screen.getByRole("button", { name: "Delete" }));

    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it("cancels on Cancel and on Escape without confirming", async () => {
    const onConfirm = vi.fn();
    render(<DeleteDialog onConfirm={onConfirm} />);
    const first = await openDelete();
    await first.user.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    });

    const second = await openDelete();
    await second.user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    });
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("stays open on a click outside", async () => {
    render(<DeleteDialog onConfirm={vi.fn()} />);
    const { user } = await openDelete();

    await user.click(document.body);

    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
  });

  it("shows the confirm button busy and stops a second click while confirming", async () => {
    const onConfirm = vi.fn();
    render(
      <AlertDialog
        open
        title="Delete 3 pages?"
        description="They move to Trash."
        confirmLabel="Delete"
        confirming
        onConfirm={onConfirm}
      />,
    );
    const user = userEvent.setup();
    const confirm = await screen.findByRole("button", { name: "Delete" });

    await user.click(confirm);

    expect(confirm).toHaveAttribute("aria-busy", "true");
    expect(onConfirm).not.toHaveBeenCalled();
  });
});
