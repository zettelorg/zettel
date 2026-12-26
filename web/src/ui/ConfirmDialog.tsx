import { AlertDialog, type AlertDialogProps } from "./AlertDialog";

export interface ConfirmDialogProps extends Omit<AlertDialogProps, "onConfirm" | "confirming"> {
  /**
   * The action, usually `() => mutation.mutateAsync(…)`. The dialog is busy until it settles,
   * closes when it succeeds and stays open when it fails. Whoever runs the action shows the error.
   */
  onConfirm: () => Promise<unknown>;
}

/**
 * An `AlertDialog` for an action that takes a moment and can fail. It also closes by itself, by
 * way of `onOpenChange`, when its owner holds `open`.
 */
export function ConfirmDialog({ onConfirm, open, onOpenChange, ...props }: ConfirmDialogProps) {
  const run = async () => {
    await onConfirm();
    if (open !== undefined) onOpenChange?.(false);
  };
  return (
    <AlertDialog
      {...props}
      {...(open !== undefined && { open })}
      onOpenChange={(next) => onOpenChange?.(next)}
      onConfirm={run}
    />
  );
}
