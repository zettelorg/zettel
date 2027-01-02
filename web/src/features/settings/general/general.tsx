import { useState } from "react";

import type { WorkspaceSummary } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { ExportLinks } from "@/features/export";
import { Button } from "@/ui";

import { Confirm } from "../shared/confirm";
import { DeleteWorkspaceDialog } from "../shared/delete-workspace";
import { Section, SettingsPage } from "../shared/frame";
import { NameForm } from "../shared/name-form";
import { atLeast } from "../shared/roles";
import { MeaningSection } from "./meaning";
import { useDeleteWorkspace, useLeaveWorkspace, useRenameWorkspace } from "./use-general";

const address = "The address stays as it is when the name changes, so links keep working.";

function NameSection({ workspace }: { workspace: WorkspaceSummary }) {
  const rename = useRenameWorkspace();
  if (atLeast(workspace.role, "admin")) {
    return (
      <Section title="Name">
        <NameForm
          key={workspace.id}
          label="Workspace name"
          about={`workspace-name:${workspace.id}`}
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

/**
 * The way out with everything: for everybody, since each gets what they can open. It says so once,
 * and never what else there is.
 */
function ExportSection({ workspace }: { workspace: WorkspaceSummary }) {
  return (
    <Section
      title="Export"
      description={`Download the pages of ${workspace.name} as files in one ZIP, in folders like the tree, with their pictures and files beside them. The export has the pages that you can open. Markdown is for other programs, and HTML opens in any browser.`}
    >
      <ExportLinks exported={{ what: "workspace" }} />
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
  const remove = useDeleteWorkspace();
  return (
    <DeleteWorkspaceDialog
      workspace={workspace}
      remove={{ ...remove, mutate: () => remove.mutate(undefined) }}
      onClose={onClose}
    />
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

/** The workspace's name, its pages as files, and the two ways out of it. Deleting is for owners. */
export function GeneralPage() {
  const workspace = useWorkspace();
  return (
    <SettingsPage title="General">
      <NameSection workspace={workspace} />
      <MeaningSection workspace={workspace} />
      <ExportSection workspace={workspace} />
      <LeaveSection workspace={workspace} />
      {workspace.role === "owner" && <DeleteSection workspace={workspace} />}
    </SettingsPage>
  );
}
