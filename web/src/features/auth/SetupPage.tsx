import { useState } from "react";

import { useSession } from "@/app/session";
import { FormError, TextField } from "@/ui";

import { AccountFields } from "./AccountFields";
import { ActionLink, AuthPage, CodeLine, SubmitButton } from "./AuthPage";
import { at } from "./form";
import { setupLink, useSetup } from "./use-setup";
import { suggestSlug } from "./slug";

const group = "grid gap-4";
const legend = "mb-3 text-xs font-semibold text-ink-faint";

/** The name of the first workspace, with the address that the server will make of it. */
function WorkspaceField({ error }: { error: string | null }) {
  const [name, setName] = useState("");
  return (
    <TextField
      label="Workspace name"
      name="workspace_name"
      autoComplete="off"
      value={name}
      onValueChange={setName}
      description={
        name.trim() === "" ? (
          "A place for the pages of one group: a family, a team, or only you."
        ) : (
          <>
            Its address will be <span className="font-medium text-ink">/w/{suggestSlug(name)}</span>
            , and stays that when you rename the workspace.
          </>
        )
      }
      error={error}
    />
  );
}

type Setup = ReturnType<typeof useSetup>;

function SetupForm({ attach, submit, problem, pending, waiting }: Setup) {
  return (
    <AuthPage
      title="Set up Zettel"
      lead={<p>This server is new. Make its first account, which is its admin, and a workspace.</p>}
    >
      <form ref={attach} onSubmit={submit} noValidate className="grid gap-6">
        <fieldset className={group}>
          <legend className={legend}>Your account</legend>
          <AccountFields problem={problem} />
        </fieldset>
        <fieldset className={group}>
          <legend className={legend}>Your first workspace</legend>
          <WorkspaceField error={at(problem, "workspace_name")} />
        </fieldset>
        <FormError>{at(problem, "form")}</FormError>
        <SubmitButton pending={pending} waiting={waiting}>
          Set up Zettel
        </SubmitButton>
      </form>
    </AuthPage>
  );
}

/** The server makes a new link at every start, so that is how to get one. */
const whereTheLinkIs = (
  <>
    <p>The server prints a new setup link each time it starts. In its log, look for this line:</p>
    <CodeLine>Set up Zettel: https://…/setup#…</CodeLine>
  </>
);

function NoLink({ malformed }: { malformed: boolean }) {
  return malformed ? (
    <AuthPage
      title="This setup link is not complete"
      lead={
        <>
          <p>Copy the whole link, up to its last character, and open it again.</p>
          {whereTheLinkIs}
        </>
      }
    />
  ) : (
    <AuthPage
      title="Open the setup link"
      lead={
        <>
          <p>Zettel is not set up yet, and only the setup link can do that.</p>
          {whereTheLinkIs}
        </>
      }
    />
  );
}

function DeadLink() {
  return (
    <AuthPage
      title="This setup link no longer works"
      lead={
        <>
          <p>It is from an earlier start of the server. Restart the server to get a new one.</p>
          {whereTheLinkIs}
        </>
      }
    />
  );
}

function AlreadySetUp({ signedIn }: { signedIn: boolean }) {
  return (
    <AuthPage
      title="Zettel is already set up"
      lead={<p>The setup link is no longer valid, because the first account exists.</p>}
      footer={
        signedIn ? null : (
          <p>No account? Accounts are made from invite links. Ask someone who is here.</p>
        )
      }
    >
      {signedIn ? (
        <ActionLink to="/">Open Zettel</ActionLink>
      ) : (
        <ActionLink to="/login">Sign in</ActionLink>
      )}
    </AuthPage>
  );
}

/** `/setup`: the first page anybody sees of a new server, reached by the link in its log. */
export function SetupPage() {
  const session = useSession();
  const link = setupLink.useToken();
  const setup = useSetup(link.status === "present" ? link.token : null);

  // While the new account is on its way into the app, the form stays, busy.
  if (session.state !== "setup_required" && !setup.pending) {
    return <AlreadySetUp signedIn={session.state === "authenticated"} />;
  }
  if (setup.failure === "link_invalid") return <DeadLink />;
  if (link.status !== "present") return <NoLink malformed={link.status === "malformed"} />;
  return <SetupForm {...setup} />;
}
