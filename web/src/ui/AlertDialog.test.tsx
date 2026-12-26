import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ALERT_DIALOG_PATIENCE_MS, AlertDialog } from "./AlertDialog";
import { Button } from "./Button";
import { dismissToast, Toaster } from "./Toast";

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
        trigger={<Button>Delete pages</Button>}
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

  it("shows and announces a failure, and is ready to try again", async () => {
    const first = deferred();
    const second = deferred();
    const onConfirm = vi
      .fn<() => Promise<void>>()
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);
    render(
      <AlertDialog
        title="Leave Family?"
        description="Someone has to invite you again."
        confirmLabel="Leave"
        failureMessage={(error) => (error instanceof Error ? error.message : "Unknown")}
        onConfirm={onConfirm}
        trigger={<Button>Delete pages</Button>}
      />,
    );
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Delete pages" }));
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Leave" }));

    await act(async () => {
      first.reject(new Error("You are the last owner."));
      await first.promise.catch(() => undefined);
    });

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("You are the last owner.");
    const confirm = within(dialog).getByRole("button", { name: "Leave" });
    expect(confirm).not.toHaveAttribute("aria-busy");
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeEnabled();

    // Trying again clears the message while the action runs.
    await user.click(confirm);
    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();
    expect(onConfirm).toHaveBeenCalledTimes(2);
  });

  it("says so when it cannot say why, and treats a throw like a rejection", async () => {
    const onConfirm = vi.fn(() => {
      throw new Error("offline");
    });
    render(<DeleteDialog onConfirm={onConfirm} />);
    const { user, dialog } = await openDelete();

    await user.click(screen.getByRole("button", { name: "Delete" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "That did not work. Try again, or cancel.",
    );
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
  });

  it("forgets the failure once the dialog is closed", async () => {
    render(<DeleteDialog onConfirm={() => Promise.reject(new Error("offline"))} />);
    const first = await openDelete();
    await first.user.click(screen.getByRole("button", { name: "Delete" }));
    await screen.findByRole("alert");
    await first.user.click(screen.getByRole("button", { name: "Cancel" }));
    await expectClosed();

    await openDelete();

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("asks the owner of a controlled dialog to close it once the promise resolves", async () => {
    const onOpenChange = vi.fn<(open: boolean) => void>();
    const user = userEvent.setup();
    render(
      <AlertDialog
        open
        onOpenChange={onOpenChange}
        title="Delete 3 pages?"
        description="They move to Trash."
        confirmLabel="Delete"
        onConfirm={() => Promise.resolve()}
      />,
    );

    await user.click(await screen.findByRole("button", { name: "Delete" }));

    await waitFor(() => {
      expect(onOpenChange).toHaveBeenCalledExactlyOnceWith(false);
    });
  });

  it("leaves a controlled dialog to its owner when the action returns no promise", async () => {
    const onConfirm = vi.fn();
    const onOpenChange = vi.fn<(open: boolean) => void>();
    function Controlled() {
      const [open, setOpen] = useState(true);
      return (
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
        onOpenChange={vi.fn()}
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

describe("AlertDialog, when the action never answers", () => {
  async function waitOutPatience() {
    render(
      <>
        <DeleteDialog onConfirm={() => stuck.promise} />
        <Toaster />
      </>,
    );
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    await user.click(screen.getByRole("button", { name: "Delete pages" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
    act(() => {
      vi.advanceTimersByTime(ALERT_DIALOG_PATIENCE_MS);
    });
    return user;
  }
  let stuck = deferred();

  beforeEach(() => {
    stuck = deferred();
    vi.useFakeTimers({ shouldAdvanceTime: true });
  });
  afterEach(() => {
    act(() => {
      dismissToast();
    });
    vi.useRealTimers();
  });

  it("lets the user leave after a while, and says so", async () => {
    const user = await waitOutPatience();

    expect(screen.getByRole("status")).toHaveTextContent("This is taking longer than usual.");
    const close = screen.getByRole("button", { name: "Close" });
    expect(close).toBeEnabled();
    expect(screen.getByRole("button", { name: "Delete" })).toHaveAttribute("aria-busy", "true");

    await user.click(close);
    await expectClosed();
  });

  it("tells a user who left when the action fails after all", async () => {
    const user = await waitOutPatience();
    await user.keyboard("{Escape}");
    await expectClosed();

    await act(async () => {
      stuck.reject(new Error("offline"));
      await stuck.promise.catch(() => undefined);
    });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "That did not work. Try again, or cancel.",
    );
  });

  it("does not reopen or close anything when the action succeeds after the user left", async () => {
    const user = await waitOutPatience();
    await user.click(screen.getByRole("button", { name: "Close" }));
    await expectClosed();

    await act(async () => {
      stuck.resolve();
      await stuck.promise;
    });

    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});
