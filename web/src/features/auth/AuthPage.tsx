import { createLink } from "@tanstack/react-router";
import type { ComponentProps, ReactNode } from "react";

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

/** Nobody makes an account by themselves, so the pages that could be mistaken for one say how. */
export const howToGetAnAccount = (
  <p>No account yet? Accounts are made from invite links. Ask someone who is here.</p>
);

/** One line to copy or to look for, such as a command or a line of the server's log. */
export function CodeLine({ children }: { children: ReactNode }) {
  return (
    <code className="block overflow-x-auto rounded-sm bg-sunken px-2.5 py-2 font-mono text-code whitespace-nowrap text-ink">
      {children}
    </code>
  );
}
