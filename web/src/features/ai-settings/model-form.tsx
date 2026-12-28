import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { AiConnection, AiModelName } from "@/api/types";
import { FormDialog, problemIn } from "@/features/settings";
import { Checkbox, TextField } from "@/ui";

import { inputOf, useSaveConnection } from "./use-connections";

/** So many of a long list are shown before somebody types a part of the name. */
const SHOWN = 100;

/** The models that the last check found. */
export function foundModels({ check }: AiConnection): readonly AiModelName[] {
  return check.state === "done" && check.list.result === "listed"
    ? check.list.models.map(({ name }) => name)
    : [];
}

export interface ModelFormProps {
  connection: AiConnection;
  onClose: () => void;
}

/** Which models of a connection may be used: from what the provider says it has, or typed by name. */
export function ModelForm({ connection, onClose }: ModelFormProps) {
  const [chosen, setChosen] = useState(() => connection.models.map(({ name }) => name));
  const [typed, setTyped] = useState("");
  const save = useSaveConnection(onClose);
  const problem = problemIn(save.error, { inputs: { models: "models" }, unknown: save.lost });
  const found = foundModels(connection);
  const name = typed.trim();
  // Those that were chosen are always there to be taken out, also when the list does not have them.
  const all = [...new Set([...connection.models.map((model) => model.name), ...found])];
  const matching = all.filter((model) => model.toLowerCase().includes(name.toLowerCase()));
  const shown = matching.slice(0, SHOWN);
  const isNew = name !== "" && !all.includes(name);
  const wanted = isNew ? [...chosen, name] : chosen;
  return (
    <FormDialog
      title={`Models of ${connection.name}`}
      description="Workspaces choose from these. One whose model you take out has no assistant until its admins choose again."
      submitLabel={isNew ? "Add this name and save" : "Save"}
      pending={save.isPending}
      error={messageAt(problem, "models") ?? messageAt(problem, "form")}
      onSubmit={() =>
        save.mutate({ id: connection.id, input: { ...inputOf(connection), models: wanted } })
      }
      onClose={onClose}
    >
      <TextField
        label={found.length === 0 ? "Name of a model" : "Find a model, or type its name"}
        value={typed}
        onValueChange={setTyped}
        maxLength={200}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        description="As the provider calls it."
      />
      {shown.length > 0 && (
        <div
          role="group"
          aria-label="Models"
          className="grid max-h-64 gap-1.5 overflow-y-auto rounded-md border border-line p-3"
        >
          {shown.map((model) => (
            <Checkbox
              key={model}
              label={<span className="wrap-anywhere">{model}</span>}
              checked={chosen.includes(model)}
              onCheckedChange={(is) =>
                setChosen(is ? [...chosen, model] : chosen.filter((one) => one !== model))
              }
            />
          ))}
        </div>
      )}
      {matching.length > shown.length && (
        <p className="text-xs text-ink-muted">
          {shown.length} of {matching.length}. Type a part of the name to see the others.
        </p>
      )}
    </FormDialog>
  );
}
