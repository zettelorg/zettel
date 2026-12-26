import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { AccessLevel, Space } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { FormDialog, problemIn } from "@/features/settings";
import { unknownOutcome } from "@/features/sharing";
import { Select, TextField } from "@/ui";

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

/** A name, an icon and who can open it. Whoever makes a space has full access to it. */
export function NewSpaceDialog({ onClose }: { onClose: () => void }) {
  const workspace = useWorkspace();
  const [name, setName] = useState("");
  const [icon, setIcon] = useState("");
  const [opening, setOpening] = useState<Opening>("everyone_edits");
  const create = useCreateSpace();
  const problem = problemIn(create.error, { inputs });
  const labels = openingLabels(workspace.name);
  const submit = () =>
    create.mutate(
      {
        name: name.trim(),
        icon: icon.trim() === "" ? null : icon.trim(),
        everyone: openings[opening].everyone,
      },
      { onSuccess: onClose },
    );
  return (
    <FormDialog
      title="New space"
      description="A space holds pages that are shared the same way. You get full access to it."
      submitLabel="Create space"
      pending={create.isPending}
      ready={name.trim() !== ""}
      error={unknownOutcome(create.error) ?? messageAt(problem, "form")}
      onSubmit={submit}
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={setName}
        maxLength={100}
        autoComplete="off"
        error={messageAt(problem, "name")}
      />
      <IconField value={icon} onValueChange={setIcon} error={messageAt(problem, "icon")} />
      <Select
        label="Who can open it"
        value={opening}
        onValueChange={setOpening}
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
  const [name, setName] = useState(space.name);
  const change = useSpaceEdit();
  const problem = problemIn(change.error, { inputs }, editRefusals);
  const typed = name.trim();
  return (
    <FormDialog
      title={`Rename “${space.name}”`}
      submitLabel="Rename"
      pending={change.isPending}
      ready={typed !== "" && typed !== space.name}
      error={unknownOutcome(change.error) ?? messageAt(problem, "form")}
      onSubmit={() =>
        change.mutate({ space, edit: { edit: "rename", name: typed } }, { onSuccess: onClose })
      }
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={setName}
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
          {
            space,
            edit: typed === "" ? { edit: "clear_icon" } : { edit: "set_icon", icon: typed },
          },
          { onSuccess: onClose },
        )
      }
      onClose={onClose}
    >
      <IconField value={icon} onValueChange={setIcon} error={messageAt(problem, "icon")} />
    </FormDialog>
  );
}
