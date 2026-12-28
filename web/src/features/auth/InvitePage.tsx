import { errorCode, errorMessage } from "@/api/errors";
import type { InviteToken } from "@/api/types";
import { Button, FormError, Skeleton } from "@/ui";
import { AuthPage } from "@/lib/auth-page";

import { ActionLink, WayOn } from "./AuthPage";
import { linkKey } from "./fragment-token";
import { InviteOffer } from "./InviteOffer";
import { inviteLink, useAcceptInvite, useInvitePreview } from "./use-invite";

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

interface AccountReadyProps {
  /** What it is called, if that is known still. */
  name: string | undefined;
  /** Where to go once they are signed in. */
  next?: string;
}

/** The account was made, and this browser could not be signed in to it. */
function AccountReady({ name = "the workspace", next }: AccountReadyProps) {
  return (
    <AuthPage
      title="Your account is ready"
      lead={
        <p>
          You have joined {name}. Signing you in did not work this time, so sign in with the address
          and password you just chose.
        </p>
      }
    >
      {/* `password`: they have one now, and nobody may take them to a provider instead. */}
      <ActionLink to="/login" search={{ ...(next !== undefined && { next }), password: true }}>
        Sign in
      </ActionLink>
    </AuthPage>
  );
}

/** It was accepted, and the answer got lost: whoever was signed in is in the workspace. */
const joined = (
  <AuthPage title="You have joined" lead={<p>The invite was accepted.</p>}>
    <WayOn />
  </AuthPage>
);

function Invite({ token, serial }: { token: InviteToken; serial: number }) {
  const accept = useAcceptInvite(token);
  const preview = useInvitePreview(token, serial, accept.pending || accept.succeeded);

  if (accept.stranded !== null) {
    const { name, slug } = accept.stranded;
    return <AccountReady name={name} next={`/w/${slug}`} />;
  }
  if (accept.failure === "already_done") {
    if (accept.sent?.kind === "current") return joined;
    return <AccountReady name={preview.data?.workspace_name} />;
  }
  if (accept.failure === "link_invalid" || errorCode(preview.error) === "link_invalid") return dead;
  if (preview.data !== undefined) {
    return <InviteOffer invite={preview.data} token={token} accept={accept} />;
  }
  if (preview.error === null) {
    return (
      <AuthPage title="Join a workspace" standIn>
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
    return <Invite key={linkKey(link)} token={link.token} serial={link.serial} />;
  }
  return (
    <UnusableInvite title="This invite link is not complete">
      Copy the whole link, up to its last character, and open it again. If that does not help, ask
      the person who sent it for a new one.
    </UnusableInvite>
  );
}
