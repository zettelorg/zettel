import type { ReactNode } from "react";

import { cx } from "../ui";

/** One primitive, or one group of its states, under a small heading. */
export function Specimen({
  title,
  note,
  children,
  className,
}: {
  title: string;
  note?: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className="min-w-0">
      <h3 className="text-sm font-semibold">{title}</h3>
      {note !== undefined && <p className="mt-0.5 max-w-[65ch] text-xs text-ink-muted">{note}</p>}
      <div className={cx("mt-3 flex flex-wrap items-end gap-3", className)}>{children}</div>
    </section>
  );
}

/** A labelled state inside a specimen, for controls that do not name their own state. */
export function State({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col items-start gap-1.5">
      {children}
      <span className="text-2xs text-ink-faint">{label}</span>
    </div>
  );
}

export function Stack({ children }: { children: ReactNode }) {
  return <div className="grid gap-10">{children}</div>;
}

/** What the page was opened with: `?section=forms&theme=dark&open=dialog`. */
export function galleryParam(name: string): string | null {
  return new URLSearchParams(window.location.search).get(name);
}
