import { useEffect, type ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type { PublicLinkSecret } from "@/api/types";
import { AppIcon } from "@/lib/app-icon/AppIcon";
import { headingLook } from "@/lib/page-heading";
import { Button } from "@/ui";

import { hrefOf } from "./address";

const APP = "Zettel";

/**
 * Names the window after what is read. Never after the address: the title of a window is kept in
 * the browser's history and shown to whoever looks at its tabs.
 */
export function useWindowTitle(title: string | null): void {
  useEffect(() => {
    document.title = title === null ? APP : `${title} · ${APP}`;
    return () => {
      document.title = APP;
    };
  }, [title]);
}

export const link =
  "rounded-xs font-medium text-accent-text underline underline-offset-[3px] hover:text-ink";

interface NoticeProps {
  title: string;
  children: ReactNode;
  /** What can be done now. */
  action?: ReactNode;
}

/** A screen that stands in the place of a page, in the middle of the window. */
function Notice({ title, children, action }: NoticeProps) {
  useWindowTitle(null);
  return (
    <main className="flex flex-1 flex-col items-center justify-center px-6 py-16 text-center">
      <AppIcon size="lg" label={APP} className="mb-5" />
      <h1 className={headingLook("screen")}>{title}</h1>
      <p className="mt-2 max-w-[42ch] text-sm text-pretty text-ink-muted">{children}</p>
      {action != null && <div className="mt-5">{action}</div>}
    </main>
  );
}

/**
 * For a link that has ended, one that was turned off and one that never was: the same words for
 * all of them, so that nobody learns from this page whether an address was ever good.
 */
export function Gone() {
  return (
    <Notice title="This link does not work any more">
      Whoever shared it may have ended it, or a part of the address is missing. Ask them for a new
      link.
    </Notice>
  );
}

/** The link is good, and shows no page at this address. */
export function NoPage({ secret }: { secret: PublicLinkSecret }) {
  return (
    <Notice
      title="This page is not shared"
      action={
        <a href={hrefOf(secret, null)} className={link}>
          Go to the page that was shared
        </a>
      }
    >
      The link does not show a page at this address. It may have been moved, deleted or restricted.
    </Notice>
  );
}

interface TroubleProps {
  error: Error;
  onRetry: () => void;
  retrying: boolean;
}

/** The server could not be asked, or has no room just now: the page may be there a moment later. */
export function Trouble({ error, onRetry, retrying }: TroubleProps) {
  return (
    <Notice
      title="This page could not be loaded"
      action={
        <Button onClick={onRetry} loading={retrying}>
          Try again
        </Button>
      }
    >
      <span role="alert">{errorMessage(error)}</span>
    </Notice>
  );
}
