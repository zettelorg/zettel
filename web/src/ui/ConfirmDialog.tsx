import { useState } from "react";

import { AlertDialog, type AlertDialogProps } from "./AlertDialog";

export interface ConfirmDialogProps extends Omit<
  AlertDialogProps,
  "onConfirm" | "confirming" | "defaultOpen"
> {
  /**
   * The action, usually `() => mutation.mutateAsync(…)`. The dialog is busy until it settles. It
   * closes on success and stays open on failure. Whoever runs the action shows the error.
   */
  onConfirm: () => Promise<unknown>;
}

/** An `AlertDialog` for an action that takes a moment and can fail. */
export function ConfirmDialog({ onConfirm, open, onOpenChange, ...props }: ConfirmDialogProps) {
  const [openByItself, setOpenByItself] = useState(false);
  const [running, setRunning] = useState(false);

  const setOpen = (next: boolean) => {
    setOpenByItself(next);
    onOpenChange?.(next);
  };

  const run = async () => {
    setRunning(true);
    try {
      await onConfirm();
      setOpen(false);
    } catch {
      // Stay open. The error is the caller's to show.
    } finally {
      setRunning(false);
    }
  };

  return (
    <AlertDialog
      {...props}
      open={open ?? openByItself}
      onOpenChange={(next) => {
        if (!running) setOpen(next);
      }}
      confirming={running}
      onConfirm={() => void run()}
    />
  );
}
