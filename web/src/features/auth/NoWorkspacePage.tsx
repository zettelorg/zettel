import { useMutation } from "@tanstack/react-query";
import { useState } from "react";

import { signOut, useMe } from "@/app/session";
import { Button } from "@/ui";
import { AuthPage } from "@/lib/auth-page";

import { ActionLink } from "./AuthPage";
import { NewWorkspaceDialog } from "./NewWorkspaceDialog";

/** `/no-workspace`: signed in, and a member of nothing. It stands outside the shell. */
export function NoWorkspacePage() {
  const { email, instance_role: role, workspaces } = useMe();
  const [creating, setCreating] = useState(false);
  const leave = useMutation({ mutationFn: signOut });
  const mayCreate = role === "admin";
  const [joined] = workspaces;
  // Made after all, by a request that somebody had given up on: the page is no longer true.
  if (joined !== undefined && !creating) {
    return (
      <AuthPage
        title={`You are in ${joined.name}`}
        lead={<p>The workspace was made while you were waiting for it.</p>}
      >
        <ActionLink to="/w/$slug" params={{ slug: joined.slug }}>
          Open {joined.name}
        </ActionLink>
      </AuthPage>
    );
  }
  return (
    <AuthPage
      title="You are in no workspace yet"
      lead={
        <>
          <p>Ask a member of a workspace for an invite link, and open it in this browser.</p>
          {mayCreate && <p>As an admin of this server, you can also make a workspace yourself.</p>}
        </>
      }
      footer={
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span className="min-w-0 wrap-anywhere">Signed in as {email}.</span>
          <Button
            variant="ghost"
            size="sm"
            loading={leave.isPending}
            onClick={() => leave.mutate()}
          >
            Sign out
          </Button>
        </p>
      }
    >
      {mayCreate && (
        <Button variant="primary" size="lg" onClick={() => setCreating(true)}>
          Create a workspace
        </Button>
      )}
      {creating && <NewWorkspaceDialog onClose={() => setCreating(false)} />}
    </AuthPage>
  );
}
