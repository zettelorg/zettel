import { errorCode, errorMessage } from "@/api/errors";
import type { InviteToken, WorkspaceSummary } from "@/api/types";
import { useSession } from "@/app/session";
import { Button, FormError, Skeleton } from "@/ui";

import { ActionLink, AuthPage } from "./AuthPage";
import { InviteOffer } from "./InviteOffer";
import { inviteLink, useAcceptInvite, useInvitePreview } from "./use-invite";

/** The way on from an invite that leads nowhere: into the app, or to the sign-in page. */
function WayOn() {
  const signedIn = useSession().state === "authenticated";
  return signedIn ? (
    <ActionLink to="/">Open Zettel</ActionLink>
  ) : (
    <ActionLink to="/login">Sign in</ActionLink>
  );
}

function UnusableInvite({ title, children }: { title: string; children: string }) {
  return (
    <AuthPage title={title} lead={<p>{children}</p>}>
      <WayOn />
    </AuthPage>
  );
}

const dead = (
  <UnusableInvite title="This invite no longer works">
    It was used already, was withdrawn, or has run out. Ask the person who sent it for a new one.
  </UnusableInvite>
);

/** The account was made, and this browser could not be signed in to it. */
function AccountReady({ workspace }: { workspace: WorkspaceSummary }) {
  return (
    <AuthPage
      title="Your account is ready"
      lead={
        <p>
          You have joined {workspace.name}. Signing you in did not work this time, so sign in with
          the address and password you just chose.
        </p>
      }
    >
      <ActionLink to="/login" search={{ next: `/w/${workspace.slug}` }}>
        Sign in
      </ActionLink>
    </AuthPage>
  );
}

function Invite({ token, serial }: { token: InviteToken; serial: number }) {
  const preview = useInvitePreview(token, serial);
  const accept = useAcceptInvite(token);

  if (accept.stranded !== null) return <AccountReady workspace={accept.stranded} />;
  if (accept.failure === "link_invalid" || errorCode(preview.error) === "link_invalid") return dead;
  if (preview.data !== undefined) {
    return <InviteOffer invite={preview.data} token={token} accept={accept} />;
  }
  if (preview.error === null) {
    return (
      <AuthPage title="Join a workspace">
        <div className="grid gap-2.5" aria-busy="true">
          <Skeleton className="h-4 w-4/5" />
          <Skeleton className="h-4 w-3/5" />
        </div>
      </AuthPage>
    );
  }
  return (
    <AuthPage title="The invite could not be opened">
      <FormError>{errorMessage(preview.error)}</FormError>
      <Button size="lg" loading={preview.isFetching} onClick={() => void preview.refetch()}>
        Try again
      </Button>
    </AuthPage>
  );
}

/** `/invite`: reached by a link that an admin of a workspace made for somebody. */
export function InvitePage() {
  const link = inviteLink.useToken();
  if (link.status === "present") {
    return <Invite key={link.serial} token={link.token} serial={link.serial} />;
  }
  return (
    <UnusableInvite title="This invite link is not complete">
      Copy the whole link, up to its last character, and open it again. If that does not help, ask
      the person who sent it for a new one.
    </UnusableInvite>
  );
}
