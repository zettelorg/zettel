import { useHealth, useInfo } from "./api/client";
import type { HealthStatus } from "./api/types";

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
  ok: "bg-emerald-500/10 text-emerald-700 ring-emerald-600/20 dark:text-emerald-400",
  degraded: "bg-amber-500/10 text-amber-700 ring-amber-600/20 dark:text-amber-400",
  pending: "bg-zinc-500/10 text-zinc-600 ring-zinc-500/20 dark:text-zinc-400",
  down: "bg-red-500/10 text-red-700 ring-red-600/20 dark:text-red-400",
};

const dotClasses: Record<BadgeTone, string> = {
  ok: "bg-emerald-500",
  degraded: "bg-amber-500",
  pending: "bg-zinc-400 animate-pulse",
  down: "bg-red-500",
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
      className={`inline-flex items-center gap-2 rounded-full px-3 py-1 font-mono text-xs font-medium ring-1 ring-inset ${toneClasses[tone]}`}
    >
      <span aria-hidden className={`size-2 rounded-full ${dotClasses[tone]}`} />
      {label}
    </span>
  );
}

function InfoPanel() {
  const info = useInfo();

  if (info.isPending) {
    return (
      <div aria-busy="true" className="space-y-3" data-testid="info-loading">
        <div className="h-7 w-40 animate-pulse rounded bg-zinc-200 dark:bg-zinc-800" />
        <div className="h-4 w-24 animate-pulse rounded bg-zinc-200 dark:bg-zinc-800" />
      </div>
    );
  }

  if (info.isError) {
    return (
      <div role="alert" className="space-y-2">
        <p className="font-medium text-red-700 dark:text-red-400">Could not reach the API.</p>
        <p className="font-mono text-xs break-all text-zinc-500">{info.error.message}</p>
        <button
          type="button"
          onClick={() => void info.refetch()}
          className="mt-2 rounded-md border border-zinc-300 px-3 py-1.5 text-sm font-medium hover:bg-zinc-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-zinc-500 dark:border-zinc-700 dark:hover:bg-zinc-800"
        >
          Retry
        </button>
      </div>
    );
  }

  return (
    <div className="space-y-1">
      <h1 className="text-2xl font-semibold tracking-tight">{info.data.name}</h1>
      <p className="font-mono text-sm text-zinc-500 tabular-nums">v{info.data.version}</p>
    </div>
  );
}

export function App() {
  return (
    <main className="flex min-h-full items-center justify-center bg-zinc-50 p-6 font-sans text-zinc-900 antialiased dark:bg-zinc-950 dark:text-zinc-100">
      <section className="w-full max-w-sm rounded-xl border border-zinc-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900">
        <header className="mb-6 flex items-center justify-between">
          <span className="text-xs font-medium tracking-widest text-zinc-500 uppercase">
            Status
          </span>
          <HealthBadge />
        </header>
        <InfoPanel />
        <footer className="mt-6 border-t border-zinc-200 pt-4 text-xs text-zinc-500 dark:border-zinc-800">
          <a
            href="/api/docs"
            className="underline decoration-zinc-300 underline-offset-4 hover:text-zinc-900 dark:decoration-zinc-700 dark:hover:text-zinc-100"
          >
            API docs
          </a>
        </footer>
      </section>
    </main>
  );
}
