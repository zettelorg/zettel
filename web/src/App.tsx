import { useHealth, useInfo } from "./api/client";
import type { HealthStatus } from "./api/types";
import { Button } from "./ui/Button";
import { cx } from "./ui/cx";
import { Skeleton } from "./ui/Skeleton";

type BadgeTone = "ok" | "degraded" | "pending" | "down";

/**
 * How each server-reported status is shown. A `Record` over the generated
 * union, so a new `HealthStatus` variant in Rust fails `tsc` until it has a
 * tone here.
 */
const healthTone: Record<HealthStatus, BadgeTone> = {
  ok: "ok",
  degraded: "degraded",
};

const toneClasses: Record<BadgeTone, string> = {
  ok: "bg-ok-soft text-ok",
  degraded: "bg-warn-soft text-warn",
  pending: "bg-tag-grey-bg text-tag-grey-ink",
  down: "bg-danger-soft text-danger",
};

function HealthBadge() {
  const health = useHealth();

  let tone: BadgeTone = "pending";
  let label = "checking";
  if (health.isError) {
    tone = "down";
    label = "unreachable";
  } else if (health.data) {
    tone = healthTone[health.data.status];
    label = health.data.status;
  }

  return (
    <span
      role="status"
      aria-label={`health: ${label}`}
      className={cx(
        "inline-flex h-6 items-center gap-1.5 rounded-full px-2.5 text-xs font-medium",
        toneClasses[tone],
      )}
    >
      <span
        aria-hidden="true"
        className={cx("size-1.5 rounded-full bg-current", tone === "pending" && "animate-skeleton")}
      />
      {label}
    </span>
  );
}

function InfoPanel() {
  const info = useInfo();

  if (info.isPending) {
    return (
      <div aria-busy="true" className="space-y-2.5" data-testid="info-loading">
        <Skeleton shape="block" className="h-7 w-40" />
        <Skeleton className="w-24" />
      </div>
    );
  }

  if (info.isError) {
    return (
      <div role="alert" className="space-y-1.5">
        <p className="font-semibold text-danger">Could not reach the API.</p>
        <p className="font-mono text-xs break-all text-ink-muted">{info.error.message}</p>
        <Button className="mt-2" onClick={() => void info.refetch()}>
          Retry
        </Button>
      </div>
    );
  }

  return (
    <div className="space-y-1">
      <h1 className="text-h2 leading-tight font-bold tracking-title">{info.data.name}</h1>
      <p className="font-mono text-xs text-ink-muted tabular-nums">v{info.data.version}</p>
    </div>
  );
}

export function App() {
  return (
    <main className="flex min-h-full items-center justify-center bg-sidebar p-6">
      <section className="w-full max-w-sm rounded-lg bg-surface p-6 shadow-md">
        <header className="mb-6 flex items-center justify-between">
          <span className="text-xs font-semibold text-ink-muted">Status</span>
          <HealthBadge />
        </header>
        <InfoPanel />
        <footer className="mt-6 text-xs">
          <a
            href="/api/docs"
            className="rounded-xs font-medium text-ink-muted underline decoration-line-strong decoration-[1.5px] underline-offset-[3px] hover:text-ink hover:decoration-accent-text"
          >
            API docs
          </a>
        </footer>
      </section>
    </main>
  );
}
