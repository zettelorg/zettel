import { useState, type ReactNode, type SyntheticEvent } from "react";

import { Button, TextField } from "@/ui";

import { problemIn } from "./refusals";

/** The request that saves a name. The result of `useMutation` is one. */
export interface NameSaving {
  mutate: (name: string) => void;
  isPending: boolean;
  isSuccess: boolean;
  error: unknown;
  /** The sentence when the answer never came: the `lost` of a change. */
  lost?: string | undefined;
}

export interface NameFormProps {
  label: string;
  /** The name as the server has it now. */
  current: string;
  description?: ReactNode;
  save: NameSaving;
}

/**
 * One name with a Save button. What was typed stays in the field when the server refuses, with
 * the reason below it, and "Saved" shows only once the server has taken it.
 */
export function NameForm({ label, current, description, save }: NameFormProps) {
  const [name, setName] = useState(current);
  const typed = name.trim();
  const changed = typed !== current;
  const ready = changed && typed !== "";

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (ready && !save.isPending) save.mutate(typed);
  };

  return (
    <form noValidate onSubmit={submit} className="flex max-w-md flex-col gap-3">
      <TextField
        label={label}
        value={name}
        onValueChange={setName}
        maxLength={100}
        autoComplete="off"
        description={description}
        error={problemIn(save.error, { inputs: {}, unknown: save.lost })?.message}
      />
      <div className="flex items-center gap-3">
        <Button type="submit" variant="primary" loading={save.isPending} disabled={!ready}>
          Save name
        </Button>
        <p role="status" className="text-sm text-ink-muted">
          {save.isSuccess && !changed && "Saved"}
        </p>
      </div>
    </form>
  );
}
