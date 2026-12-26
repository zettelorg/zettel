import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { deferred } from "../test/deferred";
import { ALERT_DIALOG_PATIENCE_MS, AlertDialog } from "./AlertDialog";
import { dismissToast, Toaster } from "./Toast";

interface OwnedProps {
  open: boolean;
  onConfirm: () => unknown;
  confirming?: boolean;
}

/** A dialog whose owner holds `open`, beside the toasts that report what it cannot. */
function Owned({ open, onConfirm, confirming = false }: OwnedProps) {
  return (
    <>
      <AlertDialog
        open={open}
        onOpenChange={() => undefined}
        title="Leave Family?"
        description="Someone has to invite you again."
        confirmLabel="Leave"
        confirming={confirming}
        failureMessage={(error) => (error instanceof Error ? error.message : "Unknown")}
        onConfirm={onConfirm}
      />
      <Toaster />
    </>
  );
}

async function fail(work: ReturnType<typeof deferred>, message: string) {
  await act(async () => {
    work.reject(new Error(message));
    await work.promise.catch(() => undefined);
  });
}

async function expectClosed() {
  await waitFor(() => {
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });
}

describe("AlertDialog, closed by its owner", () => {
  afterEach(() => {
    act(() => {
      dismissToast();
    });
    vi.useRealTimers();
  });

  it("reports with a toast a failure that comes after the owner closed it", async () => {
    const work = deferred();
    const user = userEvent.setup();
    const { rerender } = render(<Owned open onConfirm={() => work.promise} />);
    await user.click(await screen.findByRole("button", { name: "Leave" }));

    rerender(<Owned open={false} onConfirm={() => work.promise} />);
    await expectClosed();
    await fail(work, "You are the last owner.");

    expect(await screen.findByRole("alert")).toHaveTextContent("You are the last owner.");

    // Reopened, it starts clean: the failure belonged to the run that was closed.
    rerender(<Owned open onConfirm={() => work.promise} />);
    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).queryByText("You are the last owner.")).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Leave" })).not.toHaveAttribute("aria-busy");
  });

  it("does not show an old failure when the owner closes and reopens it", async () => {
    const work = deferred();
    const user = userEvent.setup();
    const { rerender } = render(<Owned open onConfirm={() => work.promise} />);
    await user.click(await screen.findByRole("button", { name: "Leave" }));
    await fail(work, "You are the last owner.");
    const shown = await screen.findByRole("alertdialog");
    expect(within(shown).getByRole("alert")).toHaveTextContent("You are the last owner.");

    rerender(<Owned open={false} onConfirm={() => work.promise} />);
    await expectClosed();
    rerender(<Owned open onConfirm={() => work.promise} />);

    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.queryByText("You are the last owner.")).not.toBeInTheDocument();
  });

  it("reports with a toast a failure that comes after the dialog left the page", async () => {
    const work = deferred();
    const user = userEvent.setup();
    const { rerender } = render(<Owned open onConfirm={() => work.promise} />);
    await user.click(await screen.findByRole("button", { name: "Leave" }));

    rerender(<Toaster />);
    await expectClosed();
    await fail(work, "You are the last owner.");

    expect(await screen.findByRole("alert")).toHaveTextContent("You are the last owner.");
  });

  it("does not ask the owner to close again when the action succeeds after it closed", async () => {
    const work = deferred();
    const onOpenChange = vi.fn<(open: boolean) => void>();
    const user = userEvent.setup();
    const dialog = (open: boolean) => (
      <AlertDialog
        open={open}
        onOpenChange={onOpenChange}
        title="Leave Family?"
        description="Someone has to invite you again."
        confirmLabel="Leave"
        onConfirm={() => work.promise}
      />
    );
    const { rerender } = render(dialog(true));
    await user.click(await screen.findByRole("button", { name: "Leave" }));

    rerender(dialog(false));
    await act(async () => {
      work.resolve();
      await work.promise;
    });

    expect(onOpenChange).not.toHaveBeenCalled();
  });

  it("promises no report when the work is tracked outside it", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<Owned open confirming onConfirm={vi.fn()} />);
    await screen.findByRole("alertdialog");

    act(() => {
      vi.advanceTimersByTime(ALERT_DIALOG_PATIENCE_MS);
    });

    const note = screen.getByRole("status");
    expect(note).toHaveTextContent(
      "This is taking longer than usual. You can close this and carry on.",
    );
    expect(note).not.toHaveTextContent("told");
    expect(screen.getByRole("button", { name: "Close" })).toBeEnabled();
  });
});
