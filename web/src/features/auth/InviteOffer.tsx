import { Link } from "@tanstack/react-router";

import type { InvitePreview, InviteRole, InviteToken } from "@/api/types";
import { Button, FormError } from "@/ui";

import { AccountFields } from "./AccountFields";
import { ActionLink, AuthPage, SubmitButton, textLink } from "./AuthPage";
import { at } from "./form";
import { InviteSignIn } from "./sso";
import type { AcceptInvite } from "./use-invite";

const asRole = {
  admin: "as an admin",
  member: "as a member",
  guest: "as a guest",
} as const satisfies Record<InviteRole, string>;

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });

/** Who invites to what, and until when. The workspace's name is in the heading. */
function Terms({ invite }: { invite: InvitePreview }) {
  const { invited_by: inviter, role, expires_at: expiresAt } = invite;
  return (
    <p>
      {inviter === null ? "You are invited" : `${inviter} invited you`} {asRole[role]}. The invite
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
            <FormError>{at(problem, "form")}</FormError>
            <SubmitButton pending={pending} waiting={waiting}>
              Create account and join
            </SubmitButton>
          </form>
        }
      />
    </AuthPage>
  );
}

function JoinAsCurrent({ invite, accept, name }: InviteOfferProps & { name: string }) {
  const { joinAsCurrent, problem, pending, waiting } = accept;
  return (
    <AuthPage
      title={`Join ${invite.workspace_name}`}
      lead={<Terms invite={invite} />}
      footer={<p>Not {name}? Sign out first, then open the invite link again.</p>}
    >
      <FormError>{at(problem, "form")}</FormError>
      <Button
        variant="primary"
        size="lg"
        loading={pending}
        disabled={waiting}
        focusableWhenDisabled
        onClick={joinAsCurrent}
      >
        Join as {name}
      </Button>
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
