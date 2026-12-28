import { useLocation } from "@tanstack/react-router";
import { useRef } from "react";

import { useSession } from "@/app/session";
import { SignInOptions, type SignInOptionsProps } from "@/features/sso";
import { Dialog } from "@/ui";

import { LoginForm } from "./LoginForm";

/** `fresh`: the person has to prove who they are now, although they may still be signed in. */
export type SignInProof = SignInOptionsProps["proof"];

export interface SignInDialogProps {
  proof: SignInProof;
  onClose: () => void;
}

const reasons = {
  any: "Your session has ended. Sign in to go on: this page stays as it is.",
  fresh: "Sign in once more to confirm that it is you. This page stays as it is.",
} as const satisfies Record<SignInProof, string>;

/**
 * Opens above the current page when the session has ended, or when an action wants fresh proof.
 * The page below stays mounted, with whatever was typed into it. A request that failed is not sent
 * again from here: reads load anew by themselves, and a write is the person's to repeat.
 */
export function SignInDialog({ proof, onClose }: SignInDialogProps) {
  const here = useLocation({ select: ({ href }) => href });
  const session = useSession();
  const password = useRef<HTMLInputElement>(null);
  // The person the page was drawn for. They may sign in as someone else, so it can be changed.
  const me = session.state === "authenticated" ? session.me : null;
  const email = me?.email ?? "";
  return (
    <Dialog
      open
      onOpenChange={onClose}
      size="sm"
      title="Sign in again"
      description={reasons[proof]}
      {...(email !== "" && { initialFocus: password })}
    >
      <SignInOptions
        place="dialog"
        proof={proof}
        returnTo={here}
        forAdmin={me?.instance_role === "admin"}
        passwordForm={
          <LoginForm
            email={email}
            {...(email !== "" && { passwordRef: password })}
            onSignedIn={onClose}
          />
        }
      />
    </Dialog>
  );
}
