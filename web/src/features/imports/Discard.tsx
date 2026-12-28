import { useState } from "react";

import type { Import } from "@/api/types";
import { Confirm } from "@/features/settings";
import { Button, type ButtonSize, type ButtonVariant } from "@/ui";

import { useCancel } from "./use-import";

export interface DiscardProps {
  shown: Import;
  /** Whose upload it is: the reader's own, or somebody else's that an admin looks at. */
  whose: "mine" | "theirs";
  label?: string;
  variant?: ButtonVariant;
  size?: ButtonSize;
  disabled?: boolean;
}

const again =
  "To import it later it has to be uploaded again, which for a large export takes as long as it did.";

/**
 * The way to give up an upload that has not been started, after a question: one press must not
 * throw away what took an hour to send.
 */
export function Discard({
  shown,
  whose,
  label = "Discard…",
  variant = "ghost",
  size = "md",
  disabled = false,
}: DiscardProps) {
  const [asking, setAsking] = useState(false);
  const discard = useCancel(
    "The upload was not discarded.",
    "We don't know if the upload was discarded.",
  );
  const name = shown.by?.display_name ?? "somebody";
  return (
    <>
      <Button variant={variant} size={size} disabled={disabled} onClick={() => setAsking(true)}>
        {label}
      </Button>
      {asking && (
        <Confirm
          tone="danger"
          title={whose === "mine" ? "Discard this upload?" : `Discard the upload of ${name}?`}
          description={`The export is removed from the server, and nothing of it is imported. ${again}`}
          confirmLabel="Discard upload"
          change={discard}
          input={shown}
          onClose={() => setAsking(false)}
        />
      )}
    </>
  );
}
