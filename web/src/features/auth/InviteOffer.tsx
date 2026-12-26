import { useMutation } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";

import { messageAt } from "@/api/form-problem";
import type { InvitePreview, InviteRole, InviteToken, WorkspaceSlug } from "@/api/types";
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

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });

/** What a page says about an invite before anybody accepts it. */
interface Words {
  title: string;
  lead: ReactNode;
}

/** "Bob invited you", or that somebody did. */
const inviterOf = ({ invited_by: inviter }: InvitePreview) =>
  inviter === null ? "You are invited" : `${inviter} invited you`;

const until = ({ expires_at: expiresAt }: InvitePreview) =>
  `The invite works until ${day.format(new Date(expiresAt))}.`;

/**
 * For whoever is not in the workspace yet. An invite to the workspace gives a role in it. One to
 * a page makes a guest of them, who sees that page and what is under it. Which page it is, the
 * link does not say before it is accepted, and neither does this page.
 */
function wordsForJoining(invite: InvitePreview): Words {
  const { grant, workspace_name: workspace } = invite;
  switch (grant.kind) {
    case "workspace":
      return {
        title: `Join ${workspace}`,
        lead: (
          <p>
            {inviterOf(invite)} {asRole[grant.role]}. {until(invite)}
          </p>
        ),
      };
    case "page":
      return {
        title: `Join ${workspace} as a guest`,
        lead: (
          <>
            <p>
              {inviterOf(invite)} to a page in this workspace. {until(invite)}
            </p>
            <p>
              As a guest you see that page and the pages under it, and nothing else in the
              workspace.
            </p>
          </>
        ),
      };
  }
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
      {...wordsForJoining(invite)}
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
    <AuthPage {...wordsForJoining(invite)} footer={<OtherWays name={name} />}>
      <FormError>{messageAt(problem, "form")}</FormError>
      <SubmitButton pending={pending} waiting={waiting} onClick={joinAsCurrent}>
        Join as {name}
      </SubmitButton>
    </AuthPage>
  );
}

type MemberOfferProps = InviteOfferProps & { slug: WorkspaceSlug };

/** An invite to the workspace has nothing for somebody who is in it. */
function NothingToJoin({ invite, slug }: MemberOfferProps) {
  return (
    <AuthPage
      title={`You are already in ${invite.workspace_name}`}
      lead={<p>There is nothing to join: this invite is for a workspace you are a member of.</p>}
    >
      <ActionLink to="/w/$slug" params={{ slug }}>
        Open {invite.workspace_name}
      </ActionLink>
    </AuthPage>
  );
}

/**
 * An invite to a page has something for a member too: the page, where they could not open it
 * before. Accepting uses the invite up, changes nothing about their role, and leads into the
 * workspace.
 */
function AcceptAsMember({ invite, accept, slug }: MemberOfferProps) {
  const { joinAsCurrent, problem, pending, waiting } = accept;
  const workspace = invite.workspace_name;
  return (
    <AuthPage
      title={`A page in ${workspace} is shared with you`}
      lead={
        <>
          <p>
            {inviterOf(invite)} to a page in {workspace}, where you are a member already.{" "}
            {until(invite)}
          </p>
          <p>
            Accepting lets you open that page and the pages under it, where you could not before.
            Your role stays as it is.
          </p>
        </>
      }
      footer={
        <p>
          <Link to="/w/$slug" params={{ slug }} className={textLink}>
            Open {workspace} without accepting
          </Link>
        </p>
      }
    >
      <FormError>{messageAt(problem, "form")}</FormError>
      <SubmitButton pending={pending} waiting={waiting} onClick={joinAsCurrent}>
        Accept the invite
      </SubmitButton>
    </AuthPage>
  );
}

/** What an invite has for a member of its workspace, by what it gives. */
function ForMember(props: MemberOfferProps) {
  switch (props.invite.grant.kind) {
    case "workspace":
      return <NothingToJoin {...props} />;
    case "page":
      return <AcceptAsMember {...props} />;
  }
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
      return <ForMember {...props} slug={viewer.slug} />;
  }
}
