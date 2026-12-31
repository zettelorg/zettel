import type { ReactNode, SyntheticEvent } from "react";

import { TypedBefore } from "@/features/changes";
import { useFormDraft, type KeptFields } from "@/lib/form-draft";
import { Button, TextField } from "@/ui";

import { problemIn } from "./refusals";

/** The request that saves a name. The result of `useMutation` is one. */
export interface NameSaving {
  mutateAsync: (name: string) => Promise<unknown>;
  isPending: boolean;
  isSuccess: boolean;
  error: unknown;
  /** The sentence when the answer never came: the `lost` of a change. */
  lost?: string | undefined;
}

export interface NameFormProps {
  label: string;
  /** What the name is of, by which it is kept while it is typed: see `useFormDraft`. */
  about: string;
  /** The name as the server has it now. */
  current: string;
  description?: ReactNode;
  save: NameSaving;
}

/**
 * One name with a Save button. What was typed stays in the field when the server refuses, with
 * the reason below it, and "Saved" shows only once the server has taken it. Until then it is kept in
 * the browser, so a reload takes nothing.
 */
export function NameForm({ label, about, current, description, save }: NameFormProps) {
  const begin = (kept: KeptFields) => ({ name: kept.text("name", current) });
  const { fields, change, storedBy, since } = useFormDraft(about, begin);
  const { name } = fields;
  const typed = name.trim();
  const changed = typed !== current;
  const ready = changed && typed !== "";

  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (ready && !save.isPending) storedBy(save.mutateAsync(typed));
  };

  return (
    <form noValidate onSubmit={submit} className="flex max-w-md flex-col gap-3">
      <TextField
        label={label}
        value={name}
        onValueChange={(next) => change({ name: next })}
        maxLength={100}
        autoComplete="off"
        description={description}
        error={problemIn(save.error, { inputs: {}, unknown: save.lost })?.message}
      />
      <TypedBefore since={since} />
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
