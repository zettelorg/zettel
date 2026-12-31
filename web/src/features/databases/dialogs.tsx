import { useState } from "react";

import { errorMessage } from "@/api/errors";
import { fitted, onOneLine } from "@/api/single-line";
import { FormDialog } from "@/features/settings";
import { FormError, TextField } from "@/ui";

export interface NameDialogProps {
  title: string;
  label: string;
  name: string;
  max: number;
  submitLabel?: string;
  /** Whether the name that it opens with can be saved as it is: for something new. */
  alwaysSaves?: boolean;
  onSave: (name: string) => Promise<unknown>;
  onClose: () => void;
}

/** Another name for a column or a view. It stays open with what was typed when the server refuses. */
export function NameDialog({
  title,
  label,
  name,
  max,
  submitLabel = "Rename",
  alwaysSaves = false,
  onSave,
  onClose,
}: NameDialogProps) {
  const [typed, setTyped] = useState(name);
  const [sending, setSending] = useState<"no" | "yes" | { error: unknown }>("no");
  const wanted = onOneLine(typed).trim();
  return (
    <FormDialog
      title={title}
      submitLabel={submitLabel}
      pending={sending === "yes"}
      ready={wanted !== ""}
      error={null}
      onClose={onClose}
      onSubmit={() => {
        if (wanted === name && !alwaysSaves) {
          onClose();
          return;
        }
        setSending("yes");
        onSave(wanted).then(onClose, (error: unknown) => setSending({ error }));
      }}
    >
      <TextField
        label={label}
        value={typed}
        onChange={(event) => setTyped(fitted(event.target.value, max).text)}
        onFocus={(event) => event.target.select()}
      />
      {typeof sending === "object" && (
        <FormError className="mt-3">{errorMessage(sending.error)}</FormError>
      )}
    </FormDialog>
  );
}
