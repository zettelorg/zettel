import { useState } from "react";

import { REMAKE } from "@/api/errors";
import { messageAt } from "@/api/form-problem";
import type { McpWrites, TokenLifetime, TokenScope } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Select, TextField } from "@/ui";

import { FormDialog } from "../shared/form-dialog";
import { problemIn } from "../shared/refusals";
import { useWhileHere } from "../shared/viewer";
import { chosenReach, ReachFields, type Where } from "./reach";
import { fitsInSpace, lifetimeOrder, lifetimes, scopes, scopesFor } from "./scopes";
import { useSpaceChoices } from "./use-spaces";
import { scopeRefusals, useCreateToken, type Made } from "./use-tokens";

export interface NewTokenDialogProps {
  /** Takes the token that was made, with its secret, and closes this form. */
  onCreated: (made: Made) => void;
  onClose: () => void;
}

/**
 * A name, what the token may do, where, and for how long. It starts with the least it can do, the
 * place has to be chosen, and an AI assistant writes everywhere with it only if its maker says so.
 */
export function NewTokenDialog({ onCreated, onClose }: NewTokenDialogProps) {
  const workspace = useWorkspace();
  const [name, setName] = useState("");
  const [scope, setScope] = useState<TokenScope>("read");
  const [where, setWhere] = useState<Where>({ kind: "unset" });
  const [mcp, setMcp] = useState<McpWrites>("refused");
  const spaces = useSpaceChoices(true);
  // A place that was chosen counts only while the spaces are there to choose from.
  const reach =
    fitsInSpace[scope] && spaces.status !== "ready" ? null : chosenReach(scope, where, mcp);
  const [lifetime, setLifetime] = useState<TokenLifetime>("quarter");
  const create = useCreateToken(onCreated);
  const whileHere = useWhileHere();
  const problem = problemIn(
    create.error,
    { inputs: { name: "name", reach: "reach" }, unknown: create.lost },
    whileHere(
      scopeRefusals.about({ workspace: workspace.name, reach: reach?.kind ?? "workspace" }),
    ),
  );
  const typed = name.trim();
  return (
    <FormDialog
      title="New token"
      description={`For a script or a program that uses ${workspace.name} as you. It can never do more than you may.`}
      submitLabel={create.remakes ? REMAKE : "Create token"}
      pending={create.isPending}
      ready={typed !== "" && reach !== null}
      error={messageAt(problem, "form")}
      onSubmit={() => {
        if (reach !== null) create.mutate({ name: typed, scope, reach, lifetime });
      }}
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
        description={
          <>
            {scopes[scope].means(workspace.name)}
            {scopes[scope].forAssistants !== null && (
              <strong className="block font-medium text-ink">{scopes[scope].forAssistants}</strong>
            )}
          </>
        }
      />
      <ReachFields
        scope={scope}
        where={where}
        onWhereChange={setWhere}
        spaces={spaces}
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
