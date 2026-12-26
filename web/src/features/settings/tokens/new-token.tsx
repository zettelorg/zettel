import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { TokenLifetime, TokenScope } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Select, TextField } from "@/ui";

import { FormDialog } from "../shared/form-dialog";
import { problemIn } from "../shared/refusals";
import type { Secret } from "../shared/secret";
import { lifetimeOrder, lifetimes, scopes, scopesFor } from "./scopes";
import { scopeRefusals, useCreateToken } from "./use-tokens";

export interface NewTokenDialogProps {
  /** Takes the secret of the token that was made, and closes this form. */
  onCreated: (secret: Secret) => void;
  onClose: () => void;
}

/** A name, what the token may do, and for how long. It starts with the least it can do. */
export function NewTokenDialog({ onCreated, onClose }: NewTokenDialogProps) {
  const workspace = useWorkspace();
  const [name, setName] = useState("");
  const [scope, setScope] = useState<TokenScope>("read");
  const [lifetime, setLifetime] = useState<TokenLifetime>("quarter");
  const create = useCreateToken(onCreated);
  const problem = problemIn(
    create.error,
    { inputs: { name: "name" } },
    scopeRefusals.about(workspace.name),
  );
  const typed = name.trim();
  return (
    <FormDialog
      title="New token"
      description={`For a script or a program that uses ${workspace.name} as you. It can never do more than you may.`}
      submitLabel="Create token"
      pending={create.isPending}
      ready={typed !== ""}
      error={messageAt(problem, "form")}
      onSubmit={() => create.mutate({ name: typed, scope, lifetime })}
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={setName}
        maxLength={100}
        autoComplete="off"
        description="What uses it, so that you know later which one to revoke."
        error={messageAt(problem, "name")}
      />
      <Select
        label="What it may do"
        value={scope}
        onValueChange={setScope}
        options={scopesFor(workspace.role).map((value) => ({
          value,
          label: scopes[value].label,
        }))}
        description={scopes[scope].means(workspace.name)}
      />
      <Select
        label="It works for"
        value={lifetime}
        onValueChange={setLifetime}
        options={lifetimeOrder.map((value) => ({ value, label: lifetimes[value] }))}
        description="Every token ends. Make a new one before it does."
      />
    </FormDialog>
  );
}
