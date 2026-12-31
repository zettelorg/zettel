import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import { unknownOutcome } from "@/api/outcome";
import { spaceMeans } from "@/api/spaces";
import type { AccessLevel, Space } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { FormDialog, problemIn } from "@/features/settings";
import { useFormDraft } from "@/lib/form-draft";
import { Select, showToast, TextField } from "@/ui";

import { editRefusals, useCreateSpace, useSpaceEdit } from "./use-spaces";

/** Who can open a new space from the start. */
type Opening = "everyone_edits" | "everyone_views" | "invited";

const openings: Record<Opening, { everyone: AccessLevel | null; means: string }> = {
  everyone_edits: {
    everyone: "edit",
    means: "Every member can read and change its pages. Guests are not included.",
  },
  everyone_views: {
    everyone: "view",
    means:
      "Every member can read its pages, and only people you add can change them. Guests are not included.",
  },
  invited: {
    everyone: null,
    means: "Only you at first. Add people and groups afterwards, under “Who can open it”.",
  },
};

const openingLabels = (workspace: string): Record<Opening, string> => ({
  everyone_edits: `Everyone in ${workspace} can edit`,
  everyone_views: `Everyone in ${workspace} can view`,
  invited: "Only people I add",
});

const order = ["everyone_edits", "everyone_views", "invited"] as const satisfies Opening[];

interface IconFieldProps {
  value: string;
  onValueChange: (value: string) => void;
  error: string | null;
}

/** One emoji, typed or pasted from the keyboard's own picker. Empty means no icon. */
function IconField({ value, onValueChange, error }: IconFieldProps) {
  return (
    <TextField
      label="Icon"
      className="max-w-40"
      value={value}
      onValueChange={onValueChange}
      autoComplete="off"
      description="Optional. One emoji."
      error={error}
    />
  );
}

const inputs = { name: "name", icon: "icon" } as const;

export interface NewSpaceDialogProps {
  onClose: () => void;
  /** Whether a toast says where the space is: for screens that do not show it by themselves. */
  says?: boolean;
}

/** A name, an icon and who can open it. Whoever makes a space has full access to it. */
export function NewSpaceDialog({ onClose, says = false }: NewSpaceDialogProps) {
  const workspace = useWorkspace();
  const draft = useFormDraft(`new-space:${workspace.id}`, (kept) => ({
    name: kept.text("name", ""),
    icon: kept.text("icon", ""),
    opening: kept.choice("opening", order, "everyone_edits"),
  }));
  const { name, icon, opening } = draft.fields;
  const create = useCreateSpace();
  const problem = problemIn(create.error, { inputs });
  const labels = openingLabels(workspace.name);
  const { everyone } = openings[opening];
  const submit = () =>
    draft.storedBy(
      create.mutateAsync(
        {
          name: name.trim(),
          ...(icon.trim() !== "" && { icon: icon.trim() }),
          ...(everyone !== null && { everyone }),
        },
        {
          onSuccess: ({ name: made }) => {
            onClose();
            if (says) showToast({ title: `“${made}” is in the sidebar, under Spaces.` });
          },
        },
      ),
    );
  return (
    <FormDialog
      title="New space"
      description={spaceMeans(workspace.name)}
      submitLabel="Create space"
      pending={create.isPending}
      ready={name.trim() !== ""}
      error={unknownOutcome(create.error) ?? messageAt(problem, "form")}
      onSubmit={submit}
      onClose={onClose}
      draft={draft}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={(next) => draft.change({ name: next })}
        maxLength={100}
        autoComplete="off"
        error={messageAt(problem, "name")}
      />
      <IconField
        value={icon}
        onValueChange={(next) => draft.change({ icon: next })}
        error={messageAt(problem, "icon")}
      />
      <Select
        label="Who can open it"
        value={opening}
        onValueChange={(next) => draft.change({ opening: next })}
        options={order.map((value) => ({ value, label: labels[value] }))}
        description={openings[opening].means}
      />
    </FormDialog>
  );
}

interface SpaceDialogProps {
  space: Space;
  onClose: () => void;
}

export function RenameSpaceDialog({ space, onClose }: SpaceDialogProps) {
  const draft = useFormDraft(`space:${space.id}`, (kept) => ({
    name: kept.text("name", space.name),
  }));
  const { name } = draft.fields;
  const save = useSpaceEdit();
  const problem = problemIn(save.error, { inputs }, editRefusals);
  const typed = name.trim();
  return (
    <FormDialog
      title={`Rename “${space.name}”`}
      submitLabel="Rename"
      pending={save.isPending}
      ready={typed !== "" && typed !== space.name}
      error={unknownOutcome(save.error) ?? messageAt(problem, "form")}
      onSubmit={() =>
        draft.storedBy(save.mutateAsync({ space, edit: { name: typed } }, { onSuccess: onClose }))
      }
      onClose={onClose}
      draft={draft}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={(next) => draft.change({ name: next })}
        maxLength={100}
        autoComplete="off"
        error={messageAt(problem, "name")}
      />
    </FormDialog>
  );
}

export function SpaceIconDialog({ space, onClose }: SpaceDialogProps) {
  const [icon, setIcon] = useState(space.icon ?? "");
  const change = useSpaceEdit();
  const problem = problemIn(change.error, { inputs });
  const typed = icon.trim();
  return (
    <FormDialog
      title={`Icon of “${space.name}”`}
      description="Leave the field empty to show the first letter of the name instead."
      submitLabel="Save icon"
      pending={change.isPending}
      ready={typed !== (space.icon ?? "")}
      error={unknownOutcome(change.error) ?? messageAt(problem, "form")}
      onSubmit={() =>
        change.mutate(
          // An empty text takes the icon away.
          { space, edit: { icon: typed } },
          { onSuccess: onClose },
        )
      }
      onClose={onClose}
    >
      <IconField value={icon} onValueChange={setIcon} error={messageAt(problem, "icon")} />
    </FormDialog>
  );
}
