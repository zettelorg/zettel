import { useMutation } from "@tanstack/react-query";
import type { ReactNode } from "react";

import { messageAt } from "@/api/form-problem";
import type { NewWorkspaces } from "@/api/types";
import { signOut, useMe } from "@/app/session";
import { Button, FormError, TextField } from "@/ui";
import { AuthPage } from "@/lib/auth-page";

import { ActionLink, SubmitButton } from "./AuthPage";
import { useFirstWorkspace } from "./use-first-workspace";

type State = NewWorkspaces["state"];

/** What is true for this person, by whether they may make a workspace. */
const leads = {
  allowed: (
    <>
      <p>A workspace is a group of people and their pages: a family, a team, or only you.</p>
      <p>
        Make one here. To join one that is there already, ask somebody in it for an invite link
        instead, and open it in this browser.
      </p>
    </>
  ),
  limit_reached: (
    <>
      <p>
        You have made as many workspaces as one person can have on this server, and are in none of
        them any more.
      </p>
      <p>
        Ask somebody in a workspace for an invite link, and open it in this browser. Or ask an admin
        of this server for another workspace.
      </p>
    </>
  ),
  only_admins: (
    <p>
      On this server only its admins make workspaces. Ask one of them, or ask somebody in a
      workspace for an invite link, and open it in this browser.
    </p>
  ),
  not_let_in: (
    <p>
      You cannot make one, because the admins of this server have not let you in as more than a
      guest. Ask one of them, or ask somebody in a workspace for an invite link, and open it in this
      browser.
    </p>
  ),
} as const satisfies Record<State, ReactNode>;

function FirstWorkspace({ first }: { first: ReturnType<typeof useFirstWorkspace> }) {
  const { attach, submit, problem, pending, waiting, name, setName } = first;
  return (
    <form ref={attach} onSubmit={submit} noValidate className="grid gap-4">
      <TextField
        label="Workspace name"
        name="name"
        autoComplete="off"
        value={name}
        onValueChange={setName}
        description="You can rename it at any time. Its address is made from this first name, and stays."
        error={messageAt(problem, "name")}
      />
      <FormError>{messageAt(problem, "form")}</FormError>
      <SubmitButton pending={pending} waiting={waiting}>
        Create workspace
      </SubmitButton>
    </form>
  );
}

/** `/no-workspace`: signed in, and a member of nothing. It stands outside the shell. */
export function NoWorkspacePage() {
  const { display_name: person, email, new_workspaces: right, workspaces } = useMe();
  const first = useFirstWorkspace(person);
  const leave = useMutation({ mutationFn: signOut });
  const [joined] = workspaces;
  // They are in one after all, and not because this form is just opening it: they joined it in another
  // tab, or it was made by a request whose answer never came.
  if (joined !== undefined && !first.pending && !first.succeeded) {
    return (
      <AuthPage title={`You are in ${joined.name}`} lead={<p>You can open it now.</p>}>
        <ActionLink to="/w/$slug" params={{ slug: joined.slug }}>
          Open {joined.name}
        </ActionLink>
      </AuthPage>
    );
  }
  return (
    <AuthPage
      title="You are in no workspace yet"
      lead={leads[right.state]}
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
      {/* Also while it is being made, when the session may say already that this was the last one. */}
      {(right.state === "allowed" || first.pending || first.succeeded) && (
        <FirstWorkspace first={first} />
      )}
    </AuthPage>
  );
}
