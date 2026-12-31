import { CancelledError, useQueryClient, useQueryErrorResetBoundary } from "@tanstack/react-query";
import {
  lazyRouteComponent,
  Link,
  useParams,
  useRouter,
  type ErrorComponentProps,
} from "@tanstack/react-router";
import { Suspense, use, useEffect, type ReactNode } from "react";

import { keys } from "@/api/keys";
import { behaviourOf, errorMessage } from "@/api/errors";
import { pageIdOf } from "@/api/page-ref";
import { hasDraft } from "@/lib/drafts";
import { AppIcon } from "@/lib/app-icon/AppIcon";
import { PageHeading } from "@/lib/page-heading";
import { Button, Spinner } from "@/ui";

import { page as pageCode } from "./code";
import { Main, ShellFrame } from "./landmark";

/**
 * Loads what this screen stands in for once more: when asked to, and by itself when someone leaves
 * and comes back. A query that failed stays in the cache, and would fail again without asking.
 */
function useAnotherTry() {
  const router = useRouter();
  const client = useQueryClient();
  const { reset } = useQueryErrorResetBoundary();

  useEffect(
    () => () => {
      client.removeQueries({
        type: "inactive",
        predicate: ({ state }) => state.status === "error" && state.data === undefined,
      });
    },
    [client],
  );

  return async () => {
    reset();
    // A workspace is missing or there because of the session.
    await client.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
    await router.invalidate();
  };
}

function Notice({ title, children }: { title: string; children: ReactNode }) {
  const tryAgain = useAnotherTry();
  // Without the shell nothing else on the screen says whose it is.
  const alone = !use(ShellFrame);
  return (
    <Main>
      <div className="flex min-h-full flex-col items-center justify-center px-6 py-16 text-center">
        {alone && <AppIcon size="lg" label="Zettel" className="mb-5" />}
        <PageHeading title={title} />
        {children}
        <div className="mt-5 flex items-center gap-4">
          <Button onClick={() => void tryAgain()}>Try again</Button>
          <Link
            to="/"
            className="rounded-xs text-sm font-medium text-accent-text underline underline-offset-[3px]"
          >
            Go to the start page
          </Link>
        </div>
      </div>
    </Main>
  );
}

const text = "mt-2 max-w-[42ch] text-sm text-pretty text-ink-muted";

const KeptTitle = lazyRouteComponent(pageCode, "KeptTitle");

/** The title that the reader typed for the page of this address and that was not saved, if any. */
function Typed() {
  const { pageRef = "" } = useParams({ strict: false });
  const page = pageIdOf(pageRef);
  if (page === null || !hasDraft(`title-draft:${page}`)) return null;
  return (
    <Suspense>
      <KeptTitle page={page} />
    </Suspense>
  );
}

/**
 * The same for an address that means nothing, a page that is gone and one the person may not see,
 * so that it tells nobody which of them it is. A title that the reader typed there themselves and that
 * was not saved is shown with it: there is no other place that it could be in.
 */
export function NotFoundScreen() {
  return (
    <Notice title="Not found">
      <p className={text}>This page does not exist, or you may not see it.</p>
      <Typed />
    </Notice>
  );
}

/** Stands in for a screen that threw, or whose data could not be loaded. */
export function ErrorScreen({ error }: ErrorComponentProps) {
  // The cache was emptied under a request, because the page is about to be left.
  if (error instanceof CancelledError) return <PendingScreen />;
  if (behaviourOf(error) === "page") return <NotFoundScreen />;
  return (
    <Notice title="Something went wrong">
      <p role="alert" className={text}>
        {errorMessage(error)}
      </p>
    </Notice>
  );
}

export function PendingScreen() {
  return (
    <Main>
      <div className="flex min-h-full items-center justify-center p-6">
        <Spinner label="Loading" />
      </div>
    </Main>
  );
}
