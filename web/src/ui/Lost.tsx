import { type ReactNode, useEffect, useEffectEvent } from "react";

import type { Later } from "@/lib/later";

import { Button } from "./Button";
import { showToast } from "./Toast";

export interface LostProps {
  code: Extract<Later<unknown>, { is: "lost" }>;
  /** What is not there, as a sentence. */
  children: ReactNode;
}

/** In the place of a part of the screen whose code could not be fetched. Everything around it goes on. */
export function Lost({ code, children }: LostProps) {
  return (
    <div
      role="alert"
      className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-sm text-ink-muted"
    >
      <span>{children}</span>
      {code.isStubborn ? (
        <Button size="sm" onClick={() => window.location.reload()}>
          Reload the page
        </Button>
      ) : (
        <Button size="sm" onClick={code.again}>
          Try again
        </Button>
      )}
    </div>
  );
}

export interface NoDialogProps {
  /** What cannot be opened: "The history". */
  what: string;
  onClose: () => void;
}

/** In the place of a dialog whose code could not be fetched: it is closed again, and that is said. Opening it asks once more. */
export function NoDialog({ what, onClose }: NoDialogProps) {
  const giveUp = useEffectEvent(() => {
    showToast({
      title: `${what} could not be loaded`,
      description: "Try again in a moment. If that does not help, reload the page.",
      tone: "danger",
    });
    onClose();
  });
  useEffect(() => giveUp(), []);
  return null;
}
