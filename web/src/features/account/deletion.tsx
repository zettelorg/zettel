import { Link } from "@tanstack/react-router";
import { useRef, useState } from "react";

import { errorCode } from "@/api/errors";
import { messageAt } from "@/api/form-problem";
import type { LeftWorkspace, WorkspaceAfter } from "@/api/types";
import { mayDeleteAccount, useMe, WorkspaceScope } from "@/app/session";
import { ExportLinks } from "@/features/export";
import { FormDialog, LoadFailure, problemIn, Section } from "@/features/settings";
import { Button, Spinner } from "@/ui";

import { deletionRefusals, useDeleteMe, useOwnDeletion } from "./use-deletion";

/** What the dialog says of a workspace, by what becomes of it. */
const fates: Record<WorkspaceAfter, string> = {
  stays:
    "It goes on without you. Your pages in shared spaces stay. Your private pages go to the trash, and are gone for good after 30 days. Those that you shared with somebody stay.",
  goes: "Nobody else is in it, so it goes with you: nobody can open it any more, and it is gone for good after 30 days.",
  needs_owner: "Others are in it, and you are its only owner. Make somebody else an owner first.",
};

function Left({ workspace }: { workspace: LeftWorkspace }) {
  const { id, name, slug, after } = workspace;
  const mine = useMe().workspaces.find((one) => one.id === id);
  return (
    <li className="border-t border-line py-3">
      <p className="font-medium wrap-anywhere text-ink">{name}</p>
      <p className="mt-0.5 mb-2 text-sm text-ink-muted">{fates[after]}</p>
      {after === "needs_owner" && (
        <Link
          to="/w/$slug/settings/members"
          params={{ slug }}
          className="text-sm font-medium text-accent-text underline underline-offset-[3px]"
        >
          Members of {name}
        </Link>
      )}
      {after !== "needs_owner" && mine !== undefined && (
        <WorkspaceScope value={mine}>
          <div role="group" aria-label={`Export ${name}`}>
            <ExportLinks exported={{ what: "workspace" }} />
          </div>
        </WorkspaceScope>
      )}
    </li>
  );
}

/** What failed, in the words of this dialog. */
function failure(error: unknown, lost: string | undefined): string | null {
  // The app opens the sign-in dialog by itself, and nothing is sent a second time.
  if (errorCode(error) === "reauthenticate")
    return "Sign in again first: this needs proof that it is you. Then choose Delete my account once more.";
  return messageAt(problemIn(error, { inputs: {}, unknown: lost }, deletionRefusals), "form");
}

const notChecked =
  "Your account was not deleted: it is not known whether all your changes are saved. Check your connection and try again. If that does not help, load the page again.";

function DeleteDialog({ onClose }: { onClose: () => void }) {
  const deletion = useOwnDeletion();
  const remove = useDeleteMe();
  const workspaces = deletion.data?.workspaces;
  const asked = useRef(false);
  const [stayed, setStayed] = useState(0);
  const [unchecked, setUnchecked] = useState(false);
  // First of all: once the account is gone nothing that is unsaved in any tab can be saved.
  const submit = async () => {
    if (asked.current) return;
    asked.current = true;
    setUnchecked(false);
    try {
      if (await mayDeleteAccount()) remove.mutate(undefined);
      else setStayed((times) => times + 1);
    } catch {
      // The code that asks could not be fetched. Nothing was sent, and the next press tries again.
      setUnchecked(true);
      setStayed((times) => times + 1);
    } finally {
      asked.current = false;
    }
  };
  return (
    <FormDialog
      tone="danger"
      title="Delete your account?"
      description="This cannot be undone. You are signed out everywhere, and your API tokens, your public links and your connection to a sign-in provider end at once. What you wrote in shared spaces stays, with its history and its comments, and is by “Deleted person” from then on. Save what you want to keep first: an export has your private pages as well."
      submitLabel="Delete my account"
      pending={remove.isPending}
      ready={workspaces?.every(({ after }) => after !== "needs_owner") ?? false}
      error={unchecked ? notChecked : failure(remove.error, remove.lost)}
      onSubmit={() => void submit()}
      onClose={onClose}
      dropped={stayed}
    >
      {deletion.isPending && <Spinner label="Loading your workspaces" />}
      {deletion.isError && workspaces === undefined && (
        <LoadFailure
          what="your workspaces"
          error={deletion.error}
          onRetry={() => void deletion.refetch()}
          retrying={deletion.isFetching}
        />
      )}
      {workspaces !== undefined && workspaces.length > 0 && (
        <ul aria-label="Your workspaces">
          {workspaces.map((workspace) => (
            <Left key={workspace.id} workspace={workspace} />
          ))}
        </ul>
      )}
    </FormDialog>
  );
}

/** The end of the account, asked about in a dialog that says what goes and what stays. */
export function DeletionSection() {
  const [asking, setAsking] = useState(false);
  return (
    <Section
      title="Delete account"
      description="Your name and email address are erased. What you wrote with others stays for them."
    >
      <Button variant="danger" onClick={() => setAsking(true)}>
        Delete account…
      </Button>
      {asking && <DeleteDialog onClose={() => setAsking(false)} />}
    </Section>
  );
}
