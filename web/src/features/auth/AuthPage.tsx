import { useQuery } from "@tanstack/react-query";
import { createLink } from "@tanstack/react-router";
import type { ComponentProps, ReactNode } from "react";

import { signInMethodsQuery } from "@/api/sign-in-methods";
import type { NewAccounts, SsoProvider } from "@/api/types";
import { useSession } from "@/app/session";
import { Button, cx } from "@/ui";
import { buttonBase, buttonVariants } from "@/ui/Button";

/** A button says its name on one line, and cuts a name that is too long for it. */
const oneLine = "min-w-0 truncate";

export interface SubmitButtonProps {
  /** The request is on its way. */
  pending: boolean;
  /** The server asked to wait before the next attempt. */
  waiting?: boolean;
  /** For an action without a form around it. With a form, the button sends the form. */
  onClick?: () => void;
  children: ReactNode;
}

/** The one button that sends a form, or acts in its place. It keeps focus while busy or held. */
export function SubmitButton({ pending, waiting = false, onClick, children }: SubmitButtonProps) {
  return (
    <Button
      type={onClick === undefined ? "submit" : "button"}
      variant="primary"
      size="lg"
      loading={pending}
      disabled={waiting}
      focusableWhenDisabled
      className="w-full min-w-0"
      {...(onClick !== undefined && { onClick })}
    >
      <span className={oneLine}>{children}</span>
    </Button>
  );
}

function ActionAnchor({ className, children, ...props }: ComponentProps<"a">) {
  return (
    <a
      {...props}
      className={cx(
        buttonBase,
        buttonVariants.primary,
        "h-control-lg w-full min-w-0 px-3.5 text-base",
        className,
      )}
    >
      <span className={oneLine}>{children}</span>
    </a>
  );
}

/**
 * The way on from a page that has no form: `<ActionLink to="/login">Sign in</ActionLink>`. It
 * looks like the button of a form and is a link, which is what leads to another page.
 */
export const ActionLink = createLink(ActionAnchor);

/** The way on from a page that leads nowhere else: into the app, or to the sign-in page. */
export function WayOn() {
  const signedIn = useSession().state === "authenticated";
  return signedIn ? (
    <ActionLink to="/">Open Zettel</ActionLink>
  ) : (
    <ActionLink to="/login">Sign in</ActionLink>
  );
}

/** How somebody without an account gets one, by what the server says about new accounts. */
const waysToAnAccount = {
  invited: () => "No account yet? Accounts are made from invite links. Ask someone who is here.",
  // Signing in through the provider is what makes the account.
  anyone: ([provider]) =>
    provider === undefined
      ? null
      : `No account yet? Continue with ${provider.name}, and one is made for you.`,
} as const satisfies Record<NewAccounts, (providers: readonly SsoProvider[]) => string | null>;

/**
 * For the pages that could be mistaken for a place to make an account: nobody makes one by
 * filling in a form here, so they say how it is done on this server. Nothing is said until the
 * server has said which way it is.
 */
export function HowToGetAnAccount() {
  const { data } = useQuery(signInMethodsQuery);
  const way = data === undefined ? null : waysToAnAccount[data.new_accounts](data.providers);
  return way === null ? null : <p>{way}</p>;
}

/** One line to copy or to look for, such as a command or a line of the server's log. */
export function CodeLine({ children }: { children: ReactNode }) {
  return (
    <code className="block overflow-x-auto rounded-sm bg-sunken px-2.5 py-2 font-mono text-code whitespace-nowrap text-ink">
      {children}
    </code>
  );
}
