import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { SetupToken } from "@/api/types";
import { useSession } from "@/app/session";
import { FormError, TextField } from "@/ui";
import { AuthPage } from "@/lib/auth-page";

import { AccountFields } from "./AccountFields";
import { ActionLink, CodeLine, HowToGetAnAccount, SubmitButton, WayOn } from "./AuthPage";
import { linkKey, type LinkToken } from "./fragment-token";
import { suggestSlug } from "./slug";
import { setupLink, useSetup } from "./use-setup";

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
      lead={
        <p>
          This server is new. Make its first account, which is its admin, and a workspace: a group
          of people and their pages.
        </p>
      }
    >
      <form ref={attach} onSubmit={submit} noValidate className="grid gap-6">
        <fieldset className={group}>
          <legend className={legend}>Your account</legend>
          <AccountFields problem={problem} />
        </fieldset>
        <fieldset className={group}>
          <legend className={legend}>Your first workspace</legend>
          <WorkspaceField error={messageAt(problem, "workspace_name")} />
        </fieldset>
        <FormError>{messageAt(problem, "form")}</FormError>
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

function AlreadySetUp() {
  const signedIn = useSession().state === "authenticated";
  return (
    <AuthPage
      title="Zettel is already set up"
      lead={<p>The setup link is no longer valid, because the first account exists.</p>}
      footer={signedIn ? null : <HowToGetAnAccount />}
    >
      <WayOn />
    </AuthPage>
  );
}

/** It is set up by this very person, and this browser could not be signed in. */
const ready = (
  <AuthPage
    title="Zettel is set up"
    lead={
      <p>
        Your account and your workspace are there. Signing you in did not work this time, so sign in
        with the address and password you just chose.
      </p>
    }
  >
    {/* The address that has the password form whatever the server is set to. */}
    <ActionLink to="/login" search={{ password: true }}>
      Sign in
    </ActionLink>
  </AuthPage>
);

function Setup({ link }: { link: LinkToken<SetupToken> }) {
  const session = useSession();
  const setup = useSetup(link.status === "present" ? link.token : null);

  if (setup.failure === "already_done") return ready;
  // While the new account is on its way into the app, the form stays, busy.
  if (session.state !== "setup_required" && !setup.pending) {
    return <AlreadySetUp />;
  }
  if (setup.failure === "link_invalid") return <DeadLink />;
  if (link.status !== "present") return <NoLink malformed={link.status === "malformed"} />;
  return <SetupForm {...setup} />;
}

/** `/setup`: the first page anybody sees of a new server, reached by the link in its log. */
export function SetupPage() {
  const link = setupLink.useToken();
  return <Setup key={linkKey(link)} link={link} />;
}
