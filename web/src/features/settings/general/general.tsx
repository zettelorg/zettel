import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { WorkspaceSummary } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Button, TextField } from "@/ui";

import { Confirm } from "../shared/confirm";
import { FormDialog } from "../shared/form-dialog";
import { Section, SettingsPage } from "../shared/frame";
import { NameForm } from "../shared/name-form";
import { problemIn } from "../shared/refusals";
import { atLeast } from "../shared/roles";
import { useDeleteWorkspace, useLeaveWorkspace, useRenameWorkspace } from "./use-general";

const address = "The address stays as it is when the name changes, so links keep working.";

function NameSection({ workspace }: { workspace: WorkspaceSummary }) {
  const rename = useRenameWorkspace();
  if (atLeast(workspace.role, "admin")) {
    return (
      <Section title="Name">
        <NameForm
          label="Workspace name"
          current={workspace.name}
          description={`Address: /w/${workspace.slug}. ${address}`}
          save={rename}
        />
      </Section>
    );
  }
  return (
    <Section title="Name">
      <p className="text-base font-medium break-words">{workspace.name}</p>
      <p className="mt-1 max-w-[64ch] text-sm text-ink-muted">
        Address: /w/{workspace.slug}. Only admins and owners can change the name.
      </p>
    </Section>
  );
}

function LeaveSection({ workspace }: { workspace: WorkspaceSummary }) {
  const [asking, setAsking] = useState(false);
  const leave = useLeaveWorkspace();
  const { name } = workspace;
  return (
    <Section
      title="Leave workspace"
      description={`You lose access to every page in ${name}. To come back, someone has to invite you again.`}
    >
      <Button onClick={() => setAsking(true)}>Leave workspace…</Button>
      {asking && (
        <Confirm
          tone="danger"
          title={`Leave ${name}?`}
          description={`You lose access to every page in ${name} at once, and your pages stay there. To come back, someone has to invite you again.`}
          confirmLabel="Leave workspace"
          change={leave}
          input={undefined}
          onClose={() => setAsking(false)}
        />
      )}
    </Section>
  );
}

function DeleteDialog({
  workspace,
  onClose,
}: {
  workspace: WorkspaceSummary;
  onClose: () => void;
}) {
  const [typed, setTyped] = useState("");
  const remove = useDeleteWorkspace();
  const { name, slug } = workspace;
  return (
    <FormDialog
      tone="danger"
      title={`Delete ${name} for everyone?`}
      description={`Every page, file, group and invite in ${name} is deleted, for all of its members. This cannot be undone. Nobody can open it from then on. Its text and files are erased from the server within minutes. Backups that were made before still have it.`}
      submitLabel="Delete workspace"
      pending={remove.isPending}
      ready={typed === slug}
      error={messageAt(problemIn(remove.error, { inputs: {}, unknown: remove.lost }), "form")}
      onSubmit={() => remove.mutate(undefined)}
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

function DeleteSection({ workspace }: { workspace: WorkspaceSummary }) {
  const [asking, setAsking] = useState(false);
  return (
    <Section
      title="Delete workspace"
      description={`Deletes ${workspace.name} with all of its pages, for everyone. This cannot be undone.`}
    >
      <Button onClick={() => setAsking(true)}>Delete workspace…</Button>
      {asking && <DeleteDialog workspace={workspace} onClose={() => setAsking(false)} />}
    </Section>
  );
}

/** The workspace's name, and the two ways out of it. Deleting is for owners. */
export function GeneralPage() {
  const workspace = useWorkspace();
  return (
    <SettingsPage title="General">
      <NameSection workspace={workspace} />
      <LeaveSection workspace={workspace} />
      {workspace.role === "owner" && <DeleteSection workspace={workspace} />}
    </SettingsPage>
  );
}
