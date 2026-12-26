import { useState } from "react";

import { REMAKE } from "@/api/errors";
import { messageAt } from "@/api/form-problem";
import type { McpWrites, TokenLifetime, TokenScope } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Select, TextField } from "@/ui";

import { FormDialog } from "../shared/form-dialog";
import { problemIn } from "../shared/refusals";
import type { Secret } from "../shared/secret";
import { useWhileHere } from "../shared/viewer";
import { chosenReach, ReachFields } from "./reach";
import { lifetimeOrder, lifetimes, scopes, scopesFor } from "./scopes";
import { scopeRefusals, useCreateToken } from "./use-tokens";

export interface NewTokenDialogProps {
  /** Takes the secret of the token that was made, and closes this form. */
  onCreated: (secret: Secret) => void;
  onClose: () => void;
}

/**
 * A name, what the token may do, where, and for how long. It starts with the least it can do,
 * and an AI assistant writes with it only if its maker says so.
 */
export function NewTokenDialog({ onCreated, onClose }: NewTokenDialogProps) {
  const workspace = useWorkspace();
  const [name, setName] = useState("");
  const [scope, setScope] = useState<TokenScope>("read");
  const [mcp, setMcp] = useState<McpWrites>("refused");
  const [lifetime, setLifetime] = useState<TokenLifetime>("quarter");
  const create = useCreateToken(onCreated);
  const whileHere = useWhileHere();
  const problem = problemIn(
    create.error,
    { inputs: { name: "name", reach: "reach" } },
    whileHere(scopeRefusals.about(workspace.name)),
  );
  const typed = name.trim();
  return (
    <FormDialog
      title="New token"
      description={`For a script or a program that uses ${workspace.name} as you. It can never do more than you may.`}
      submitLabel={create.remakes ? REMAKE : "Create token"}
      pending={create.isPending}
      ready={typed !== ""}
      error={messageAt(problem, "form")}
      onSubmit={() =>
        create.mutate({ name: typed, scope, reach: chosenReach(scope, mcp), lifetime })
      }
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={setName}
        maxLength={100}
        autoComplete="off"
        description="Name the program, for example Claude Code on the laptop: one token per program, so that you know later which one to revoke."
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
      <ReachFields
        scope={scope}
        mcp={mcp}
        onMcpChange={setMcp}
        error={messageAt(problem, "reach")}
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
