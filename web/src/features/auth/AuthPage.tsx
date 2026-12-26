import { createLink } from "@tanstack/react-router";
import type { ComponentProps, ReactNode } from "react";

import { useSession } from "@/app/session";
import { PageHeading } from "@/lib/page-heading";
import { Button, cx } from "@/ui";
import { buttonBase, buttonVariants } from "@/ui/Button";

/** A link in running text, on these pages and in their dialogs. */
export const textLink =
  "rounded-xs font-medium text-accent-text underline underline-offset-[3px] hover:decoration-2";

export interface AuthPageProps {
  /** The one heading of the page, and the title of the window. */
  title: string;
  /** A sentence or two under the heading: what this page is for, or what happened. */
  lead?: ReactNode;
  /** The form, or the way on. */
  children?: ReactNode;
  /** Under the panel: what to do when this page is not the one somebody needs. */
  footer?: ReactNode;
}

/**
 * The frame of every page that comes before the app: setup, sign-in, reset, invite. They stand
 * outside the shell, so each brings its own landmark and heading.
 */
export function AuthPage({ title, lead, children, footer }: AuthPageProps) {
  return (
    <main className="flex min-h-full flex-col items-center bg-sidebar px-4 pt-10 pb-12 shell:pt-[13vh]">
      <div className="w-full max-w-[25rem]">
        <p className="mb-5 flex items-center gap-2.5 px-1 text-lg font-semibold tracking-title">
          <span
            aria-hidden="true"
            className="grid size-7 place-items-center rounded-sm bg-accent text-base font-bold text-on-accent"
          >
            Z
          </span>
          Zettel
        </p>
        <div className="rounded-lg bg-surface px-5 py-6 shadow-sm shell:px-7 shell:py-7">
          <PageHeading title={title} className="text-balance" />
          {lead != null && (
            <div className="mt-2 grid gap-2 text-base text-pretty text-ink-muted">{lead}</div>
          )}
          {children != null && <div className="mt-5 grid gap-4">{children}</div>}
        </div>
        {footer != null && (
          <div className="mt-4 grid gap-1.5 px-1 text-sm text-pretty text-ink-muted">{footer}</div>
        )}
      </div>
    </main>
  );
}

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
      className="w-full"
      {...(onClick !== undefined && { onClick })}
    >
      {children}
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
        "h-control-lg w-full px-3.5 text-base",
        className,
      )}
    >
      {children}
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
