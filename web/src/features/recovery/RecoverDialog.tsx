import { useState } from "react";

import type { UnsentText } from "@/editor";
import { useOnePress } from "@/lib/one-press";
import { Button, Dialog, FormError } from "@/ui";

import { UnsentGate } from "./Unsent";

/** How far the recovery is: asked about, on its way, or done by this tab. */
export type Recovering = "asking" | "pending" | "done";

export interface RecoverDialogProps {
  /** What is put in place of the damaged text, as it reads after "the page gets": "the text it had on …". */
  what: string;
  /** What the person typed on the page that the server never got, or `null`. */
  unsent: UnsentText | null;
  state: Recovering;
  /** The sentence about an attempt that failed, or `null`. */
  failure: string | null;
  onRecover: () => void;
  onClose: () => void;
  /** Loads the page anew, which shows the recovered text. */
  onReload: () => void;
}

const KEPT = "What is damaged is taken out of the page, and kept aside on the server.";

/**
 * The question before a damaged page is recovered, and what follows until the page is loaded
 * anew. Unsent text comes first: the page it is on is given up by the recovery, so the button
 * stays shut until the text is copied, or the person has said that they do not need it. Once the
 * request is sent, the dialog stays: whatever the workspace says of the page meanwhile, this is
 * who recovered it.
 */
export function RecoverDialog({
  what,
  unsent,
  state,
  failure,
  onRecover,
  onClose,
  onReload,
}: RecoverDialogProps) {
  const [dealt, setDealt] = useState(false);
  const press = useOnePress(state === "pending");
  const free = unsent === null || dealt;
  if (state === "done") {
    return (
      <Dialog
        open
        // It is done: there is nothing to go back to.
        onOpenChange={() => undefined}
        size="md"
        title="The page is recovered"
        description={`It has ${what}, and is loaded anew now. Everybody else gets it when they reload the page.`}
        footer={
          <Button variant="primary" onClick={onReload}>
            Reload page
          </Button>
        }
      >
        {unsent !== null && (
          <p role="status" className="text-sm text-pretty text-ink-muted">
            Your browser may ask whether to leave the page, because of the text that was not saved.
            You have dealt with that text: leave.
          </p>
        )}
      </Dialog>
    );
  }
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && state === "asking") onClose();
      }}
      size="md"
      title={unsent === null ? "Recover this page?" : "First, what you typed and was not saved"}
      description={
        unsent === null
          ? `The page gets ${what}. ${KEPT} Everybody else gets it when they reload the page.`
          : "The server never got this. It is not in what the page is recovered with, and it is gone from this browser once the page is recovered. Copy it now, and add it to the page again afterwards."
      }
      footer={
        <>
          <Button disabled={state === "pending"} onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={state === "pending"}
            disabled={!free}
            onClick={() => press(onRecover)}
          >
            Recover the page
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {unsent !== null && (
          <>
            <UnsentGate unsent={unsent} onDealt={setDealt} />
            <p className="text-sm text-pretty text-ink-muted">
              The page gets {what}. {KEPT}
            </p>
          </>
        )}
        <FormError>{failure}</FormError>
      </div>
    </Dialog>
  );
}
