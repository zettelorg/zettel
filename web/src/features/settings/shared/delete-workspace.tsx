import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { WorkspaceSummary } from "@/api/types";
import { TextField } from "@/ui";

import { FormDialog } from "./form-dialog";
import { problemIn } from "./refusals";

export interface DeleteWorkspaceDialogProps {
  workspace: Pick<WorkspaceSummary, "name" | "slug">;
  /** From `useChange`. */
  remove: { isPending: boolean; error: unknown; lost: string | undefined; mutate: () => void };
  onClose: () => void;
}

/** Asks before a workspace is deleted, by an owner of it or by an admin of the server. */
export function DeleteWorkspaceDialog({
  workspace: { name, slug },
  remove,
  onClose,
}: DeleteWorkspaceDialogProps) {
  const [typed, setTyped] = useState("");
  return (
    <FormDialog
      tone="danger"
      title={`Delete ${name} for everyone?`}
      description={`Every page, file, group and invite in ${name} is deleted, for all of its members. This cannot be undone. Nobody can open it from then on. Its text and files are erased from the server within minutes. Backups that were made before still have it.`}
      submitLabel="Delete workspace"
      pending={remove.isPending}
      ready={typed === slug}
      error={messageAt(problemIn(remove.error, { inputs: {}, unknown: remove.lost }), "form")}
      onSubmit={remove.mutate}
      onClose={onClose}
    >
      <TextField
        label={`Type ${slug} to confirm`}
        value={typed}
        onValueChange={setTyped}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
      />
    </FormDialog>
  );
}
