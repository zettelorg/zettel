import { useQueryErrorResetBoundary } from "@tanstack/react-query";
import { Link, useRouter, type ErrorComponentProps } from "@tanstack/react-router";
import type { ReactNode } from "react";

import { behaviourOf, errorMessage } from "@/api/errors";
import { Button, Spinner } from "@/ui";

function Notice({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex min-h-full flex-col items-center justify-center px-6 py-16 text-center">
      <h1 className="text-h2 leading-tight font-bold tracking-title">{title}</h1>
      {children}
    </div>
  );
}

const text = "mt-2 max-w-[42ch] text-sm text-pretty text-ink-muted";

/**
 * The same for an address that means nothing, a page that is gone and one the person may not see,
 * so that it tells nobody which of them it is.
 */
export function NotFoundScreen() {
  return (
    <Notice title="Not found">
      <p className={text}>This page does not exist, or you may not see it.</p>
      <Link
        to="/"
        className="mt-5 rounded-xs text-sm font-medium text-accent-text underline underline-offset-[3px]"
      >
        Go to the start page
      </Link>
    </Notice>
  );
}

/** Stands in for a screen that threw, or whose data could not be loaded. */
export function ErrorScreen({ error }: ErrorComponentProps) {
  const router = useRouter();
  const { reset } = useQueryErrorResetBoundary();
  if (behaviourOf(error) === "page") return <NotFoundScreen />;
  return (
    <Notice title="Something went wrong">
      <p role="alert" className={text}>
        {errorMessage(error)}
      </p>
      <Button
        className="mt-5"
        onClick={() => {
          reset();
          void router.invalidate();
        }}
      >
        Try again
      </Button>
    </Notice>
  );
}

export function PendingScreen() {
  return (
    <div className="flex min-h-full items-center justify-center p-6">
      <Spinner label="Loading" />
    </div>
  );
}
