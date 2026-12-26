import { useMutation } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";

import { messageAt } from "@/api/form-problem";
import type { InvitePreview, InvitePreviewGrant, InviteRole, InviteToken } from "@/api/types";
import { signOut } from "@/app/session";
import { InviteSignIn } from "@/features/sso";
import { Button, FormError } from "@/ui";
import { AuthPage, textLink } from "@/lib/auth-page";

import { AccountFields } from "./AccountFields";
import { ActionLink, SubmitButton } from "./AuthPage";
import type { AcceptInvite } from "./use-invite";

const asRole = {
  admin: "as an admin",
  member: "as a member",
  guest: "as a guest",
} as const satisfies Record<InviteRole, string>;

/** What the invite is for, after "invited you". */
function toWhat(grant: InvitePreviewGrant): string {
  switch (grant.kind) {
    case "workspace":
      return asRole[grant.role];
    case "page":
      return "to a page";
  }
}

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });

/** Who invites to what, and until when. The workspace's name is in the heading. */
function Terms({ invite }: { invite: InvitePreview }) {
  const { invited_by: inviter, grant, expires_at: expiresAt } = invite;
  return (
    <p>
      {inviter === null ? "You are invited" : `${inviter} invited you`} {toWhat(grant)}. The invite
      works until {day.format(new Date(expiresAt))}.
    </p>
  );
}

export interface InviteOfferProps {
  invite: InvitePreview;
  token: InviteToken;
  accept: AcceptInvite;
}

function JoinAsNew({ invite, token, accept }: InviteOfferProps) {
  const { attach, joinAsNew, problem, pending, waiting } = accept;
  return (
    <AuthPage
      title={`Join ${invite.workspace_name}`}
      lead={<Terms invite={invite} />}
      footer={
        <p>
          Already have an account?{" "}
          <Link to="/login" search={{ next: "/invite" }} className={textLink}>
            Sign in
          </Link>
          , and join with it.
        </p>
      }
    >
      <InviteSignIn
        token={token}
        passwordForm={
          <form ref={attach} onSubmit={joinAsNew} noValidate className="grid gap-4">
            <AccountFields problem={problem} />
            <FormError>{messageAt(problem, "form")}</FormError>
            <SubmitButton pending={pending} waiting={waiting}>
              Create account and join
            </SubmitButton>
          </form>
        }
      />
    </AuthPage>
  );
}

/** For somebody else at this browser, and for whoever does not want to join now. */
function OtherWays({ name }: { name: string }) {
  // A sign-out that fails says so in a toast, and the person is still signed in.
  const leave = useMutation({ mutationFn: signOut });
  return (
    <>
      <p>
        Not {name}? Sign out, then open the invite link again: signing out forgets it here.{" "}
        <Button variant="ghost" size="sm" loading={leave.isPending} onClick={() => leave.mutate()}>
          Sign out
        </Button>
      </p>
      <p>
        <Link to="/" className={textLink}>
          Open Zettel without joining
        </Link>
      </p>
    </>
  );
}

function JoinAsCurrent({ invite, accept, name }: InviteOfferProps & { name: string }) {
  const { joinAsCurrent, problem, pending, waiting } = accept;
  return (
    <AuthPage
      title={`Join ${invite.workspace_name}`}
      lead={<Terms invite={invite} />}
      footer={<OtherWays name={name} />}
    >
      <FormError>{messageAt(problem, "form")}</FormError>
      <SubmitButton pending={pending} waiting={waiting} onClick={joinAsCurrent}>
        Join as {name}
      </SubmitButton>
    </AuthPage>
  );
}

/** What an invite offers to whoever opened it. */
export function InviteOffer(props: InviteOfferProps) {
  const { viewer } = props.invite;
  switch (viewer.viewer) {
    case "anonymous":
      return <JoinAsNew {...props} />;
    case "signed_in":
      return <JoinAsCurrent {...props} name={viewer.display_name} />;
    case "member":
      return (
        <AuthPage
          title={`You are already in ${props.invite.workspace_name}`}
          lead={
            <p>There is nothing to join: this invite is for a workspace you are a member of.</p>
          }
        >
          <ActionLink to="/w/$slug" params={{ slug: viewer.slug }}>
            Open {props.invite.workspace_name}
          </ActionLink>
        </AuthPage>
      );
  }
}
