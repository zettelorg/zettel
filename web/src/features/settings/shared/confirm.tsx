import type { ReactNode } from "react";

import { AlertDialog, type AlertDialogTone } from "@/ui";

/** The question before a change: what it does, whether it can be undone, and the verb to say yes. */
export interface Question {
  title: string;
  description: ReactNode;
  confirmLabel: string;
  /** `danger` when something is lost or someone is shut out. */
  tone: AlertDialogTone;
}

/** The part of `useChange` a confirm dialog needs. */
export interface Confirmable<Input> {
  confirmed: (input: Input) => Promise<unknown>;
  explain: (input: Input, error: unknown) => string;
}

export interface ConfirmProps<Input> extends Question {
  /** The change to make, from `useChange`. Its words for a failure are the dialog's too. */
  change: Confirmable<Input>;
  /** What to change. */
  input: Input;
  onClose: () => void;
  /** Where the focus goes afterwards, if the change takes away what had it: see `AlertDialog`. */
  finalFocus?: () => HTMLElement | null | true;
}

/**
 * Asks before a change that waits for the server: removing, revoking, anything about roles. Its
 * owner shows it while there is something to ask. The dialog is busy until the request has
 * settled and closes when it succeeded. A refusal stays in the dialog, in the sentence the change
 * has for it at that moment, and nowhere else.
 */
export function Confirm<Input>({ change, input, onClose, ...question }: ConfirmProps<Input>) {
  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      {...question}
      onConfirm={() => change.confirmed(input)}
      failureMessage={(error) => change.explain(input, error)}
    />
  );
}
