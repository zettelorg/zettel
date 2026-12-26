import { useId, type ReactNode } from "react";

import { PageHeading } from "@/lib/page-heading";

export interface StandaloneProps {
  /** The one heading of the page, and the title of the window. */
  title: string;
  children: ReactNode;
}

/**
 * A page that stands outside the shell, as the sign-in page does, and looks like it: the name of
 * the app above one panel. It brings its own landmark and heading.
 */
export function Standalone({ title, children }: StandaloneProps) {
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
          <div className="mt-3 grid gap-4 text-base text-pretty">{children}</div>
        </div>
      </div>
    </main>
  );
}

export interface SectionProps {
  title: string;
  /** Beside the heading: a `Badge` that says how this part stands. */
  state?: ReactNode;
  description?: ReactNode;
  children: ReactNode;
}

/** One topic of a settings page, under a heading of its own, as the other settings pages draw it. */
export function Section({ title, state, description, children }: SectionProps) {
  const titleId = useId();
  return (
    <section
      aria-labelledby={titleId}
      className="border-t border-line py-8 first:border-t-0 first:pt-0 last:pb-0"
    >
      <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
        <h2 id={titleId} className="text-lg leading-tight font-semibold">
          {title}
        </h2>
        {state}
      </div>
      {description != null && (
        <p className="mt-1.5 max-w-[64ch] text-sm text-pretty text-ink-muted">{description}</p>
      )}
      <div className="mt-4">{children}</div>
    </section>
  );
}
