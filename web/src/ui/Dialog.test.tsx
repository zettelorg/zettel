import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef, useState } from "react";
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

function DeleteDialog({ onConfirm }: { onConfirm: () => unknown }) {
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

async function expectClosed() {
  await waitFor(() => {
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });
}

/** A promise settled by the test, standing in for a request. */
function deferred() {
  let resolve: () => void = () => undefined;
  let reject: (reason: Error) => void = () => undefined;
  const promise = new Promise<void>((onResolve, onReject) => {
    resolve = onResolve;
    reject = onReject;
  });
  return { promise, resolve, reject };
}

describe("AlertDialog", () => {
  it("starts with focus on Cancel, the choice that loses nothing", async () => {
    const ref = createRef<HTMLDivElement>();
    render(
      <AlertDialog
        ref={ref}
        defaultOpen
        title="Delete 3 pages?"
        description="They move to Trash."
        confirmLabel="Delete"
        onConfirm={vi.fn()}
      />,
    );
    const dialog = await screen.findByRole("alertdialog", { name: "Delete 3 pages?" });

    expect(dialog).toHaveAccessibleDescription("They move to Trash.");
    expect(ref.current).toBe(dialog);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    });
  });

  it("runs the action once and closes, so a second click cannot repeat it", async () => {
    const onConfirm = vi.fn();
    render(<DeleteDialog onConfirm={onConfirm} />);
    const { user } = await openDelete();

    await user.dblClick(screen.getByRole("button", { name: "Delete" }));

    await expectClosed();
    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it("is busy and cannot be dismissed while the action's promise is pending", async () => {
    const work = deferred();
    const onConfirm = vi.fn(() => work.promise);
    render(<DeleteDialog onConfirm={onConfirm} />);
    const { user } = await openDelete();
    const confirm = screen.getByRole("button", { name: "Delete" });

    await user.click(confirm);
    await waitFor(() => {
      expect(confirm).toHaveAttribute("aria-busy", "true");
    });
    await user.click(confirm);
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onConfirm).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();

    await act(async () => {
      work.resolve();
      await work.promise;
    });
    await expectClosed();
  });

  it("stays open, ready to try again, when the action fails", async () => {
    const work = deferred();
    const onConfirm = vi.fn(() => work.promise);
    render(<DeleteDialog onConfirm={onConfirm} />);
    const { user } = await openDelete();
    await user.click(screen.getByRole("button", { name: "Delete" }));

    await act(async () => {
      work.reject(new Error("offline"));
      await work.promise.catch(() => undefined);
    });

    const confirm = screen.getByRole("button", { name: "Delete" });
    await waitFor(() => {
      expect(confirm).not.toHaveAttribute("aria-busy");
    });
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeEnabled();
  });

  it("leaves a controlled dialog to its owner after a confirm", async () => {
    const onConfirm = vi.fn();
    const onOpenChange = vi.fn<(open: boolean) => void>();
    function Controlled() {
      const [open, setOpen] = useState(true);
      return (
        <>
          <AlertDialog
            open={open}
            onOpenChange={(next) => {
              onOpenChange(next);
              setOpen(next);
            }}
            title="Delete 3 pages?"
            description="They move to Trash."
            confirmLabel="Delete"
            onConfirm={onConfirm}
          />
          <button type="button" onClick={() => setOpen(false)}>
            Done elsewhere
          </button>
        </>
      );
    }
    const user = userEvent.setup();
    render(<Controlled />);

    await user.click(await screen.findByRole("button", { name: "Delete" }));

    expect(onConfirm).toHaveBeenCalledOnce();
    expect(onOpenChange).not.toHaveBeenCalled();
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();

    await user.keyboard("{Escape}");
    expect(onOpenChange).toHaveBeenLastCalledWith(false);
    await expectClosed();
  });

  it("cancels on Cancel and on Escape without confirming", async () => {
    const onConfirm = vi.fn();
    render(<DeleteDialog onConfirm={onConfirm} />);
    const first = await openDelete();
    await first.user.click(screen.getByRole("button", { name: "Cancel" }));
    await expectClosed();

    const second = await openDelete();
    await second.user.keyboard("{Escape}");
    await expectClosed();
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("stays open on a click outside", async () => {
    render(<DeleteDialog onConfirm={vi.fn()} />);
    const { user } = await openDelete();

    await user.click(document.body);

    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
  });

  it("shows work tracked outside as busy and stops a second click", async () => {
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
