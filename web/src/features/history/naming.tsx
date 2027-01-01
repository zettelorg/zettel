import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { KeyboardEvent, SyntheticEvent } from "react";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { KeptVersion } from "@/api/types";
import { refusals, said, shownHere, TypedBefore } from "@/features/changes";
import { useFormDraft } from "@/lib/form-draft";
import { Button, TextField } from "@/ui";

import { focusShown } from "@/lib/focus";
import type { Where } from "./queries";
import { timeOf } from "./words";

const NAME_CHARS = 100;

const known = refusals(
  ["not_found", "This version is gone, so it cannot be named. Choose another one."],
  ["forbidden", "You can no longer edit this page, so you cannot name its versions."],
);

/**
 * Names a version, renames it, or takes its name away (`null`). The list is read again after
 * each, whatever came of it: a version that cannot be named any more is gone from it.
 */
function useRename(where: Where, version: KeptVersion, onDone: () => void) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (name: string | null) =>
      request("PUT /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/name", {
        path: { ...where, version_id: version.id },
        // An empty name takes the one that it has away.
        body: { name: name ?? "" },
      }),
    onSuccess: onDone,
    onSettled: () =>
      client.invalidateQueries({
        queryKey: keys.versions(where.workspace_id, where.page_id),
        exact: true,
      }),
    meta: shownHere,
  });
}

/**
 * Takes the focus once, when the field appears: it stands where the line was that was pressed. One
 * function for every drawing, since React calls a new one again each time.
 */
function takeFocus(field: HTMLInputElement | null): void {
  focusShown(field);
}

export interface NamingProps {
  where: Where;
  version: KeptVersion;
  /** Saved or given up: the line is a line again. */
  onClose: () => void;
}

/**
 * The line of a version while it is given a name: a field in its place, and what can be done
 * with it. The name is one line of up to 100 characters. Escape leaves the field and keeps
 * what was typed for the next time, Cancel gives it up, and both leave the dialog open.
 */
export function Naming({ where, version, onClose }: NamingProps) {
  const was = version.name ?? "";
  const draft = useFormDraft(`version:${version.id}`, (kept) => ({ name: kept.text("name", was) }));
  const { name } = draft.fields;
  const rename = useRename(where, version, onClose);
  const typed = name.trim();
  const isReady = typed !== "" && typed !== version.name;
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (isReady && !rename.isPending) draft.storedBy(rename.mutateAsync(typed));
  };
  const cancel = () => {
    draft.forget();
    onClose();
  };
  const giveUp = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    // The dialog around it would take the key for its own, and close.
    event.stopPropagation();
    onClose();
  };
  const failed = rename.error !== null && errorCode(rename.error) !== "unauthenticated";
  return (
    <form noValidate onSubmit={submit} className="rounded-sm bg-sunken p-2.5">
      <TextField
        label={`Name of the version of ${timeOf(version.at)}`}
        hideLabel
        value={name}
        onValueChange={(next) => draft.change({ name: next })}
        maxLength={NAME_CHARS}
        autoComplete="off"
        ref={takeFocus}
        onKeyDown={giveUp}
        placeholder="Name this version"
        description="A version with a name is kept for as long as the page."
        error={failed ? said(rename.error, known) : null}
      />
      <TypedBefore since={draft.since} />
      <div className="mt-2 flex flex-wrap gap-1.5">
        <Button
          type="submit"
          size="sm"
          variant="primary"
          loading={rename.isPending}
          disabled={!isReady}
          onKeyDown={giveUp}
        >
          Save name
        </Button>
        <Button size="sm" variant="ghost" onKeyDown={giveUp} onClick={cancel}>
          Cancel
        </Button>
        {version.name !== null && (
          <Button
            size="sm"
            variant="ghost"
            disabled={rename.isPending}
            onKeyDown={giveUp}
            onClick={() => rename.mutate(null)}
          >
            Remove name
          </Button>
        )}
      </div>
      {version.name !== null && (
        <p className="mt-2 text-xs text-pretty text-ink-muted">
          Without its name a version is kept like the others, which get fewer as they age: it can be
          gone within the hour.
        </p>
      )}
    </form>
  );
}
