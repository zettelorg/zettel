import type { ReactNode } from "react";

import { AlertDialog, type AlertDialogTone } from "@/ui";

import { said, type Refusals } from "./refusals";

/** The question before a change: what it does, whether it can be undone, and the verb to say yes. */
export interface Question {
  title: string;
  description: ReactNode;
  confirmLabel: string;
  /** `danger` when something is lost or someone is shut out. */
  tone: AlertDialogTone;
}

export interface ConfirmProps extends Question {
  /** Makes the change. The dialog is busy until the request settles, and closes when it succeeded. */
  onConfirm: () => Promise<unknown>;
  /**
   * What did not happen, with the name of what it was about: "Ben was not removed." It leads the
   * reason, in the dialog and in the toast for someone who left the dialog before the answer.
   */
  notDone: string;
  /** The refusals this change has its own words for. Any other is said in the server's. */
  refusals?: Refusals;
  onClose: () => void;
}

/**
 * Asks before a change that waits for the server: removing, revoking, anything about roles. Its
 * owner shows it while there is something to ask. A refusal stays in the dialog, in words.
 */
export function Confirm({ onConfirm, notDone, refusals, onClose, ...question }: ConfirmProps) {
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      {...question}
      onConfirm={onConfirm}
      failureMessage={(error) => `${notDone} ${said(error, refusals)}`}
    />
  );
}
