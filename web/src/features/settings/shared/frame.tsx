import { Link, type LinkProps } from "@tanstack/react-router";
import { useId, type ReactNode } from "react";

import { PageHeading } from "@/lib/page-heading";

export interface FrameItem {
  label: string;
  /** Where it leads: `{ to: "/account/profile" }`. The router checks it against its routes. */
  link: LinkProps;
  /** Called when the link is pointed at or focused: the moment to load what the page needs. */
  onIntent?: () => void;
}

export interface SettingsFrameProps {
  /** Whose settings these are: "Family settings", "Your account". It names the navigation. */
  area: string;
  items: readonly FrameItem[];
  children: ReactNode;
}

const tab =
  "inline-flex h-control-lg items-center border-b-2 border-transparent px-2.5 text-sm whitespace-nowrap text-ink-muted -outline-offset-2 transition-colors hover:text-ink aria-[current=page]:border-accent-text aria-[current=page]:font-semibold aria-[current=page]:text-ink";

/**
 * What every settings screen sits in: the name of the area, its pages as a row of links, and the
 * page below. The row scrolls sideways on a narrow screen, so every page stays one tap away.
 */
export function SettingsFrame({ area, items, children }: SettingsFrameProps) {
  const areaId = useId();
  return (
    <div className="@container mx-auto w-full max-w-[62rem] px-gutter pt-6 pb-24 shell:pt-10">
      {/* Pulled out by the padding of a tab, so that its text starts where the page's does. */}
      <nav aria-labelledby={areaId} className="-mx-2.5 border-b border-line">
        <p id={areaId} className="mb-1 truncate px-2.5 text-sm font-medium text-ink-muted">
          {area}
        </p>
        <ul className="-mb-px flex gap-1 overflow-x-auto">
          {items.map(({ label, link, onIntent }) => (
            <li key={label} className="shrink-0">
              <Link
                {...link}
                className={tab}
                onMouseEnter={onIntent}
                onFocus={onIntent}
                onTouchStart={onIntent}
              >
                {label}
              </Link>
            </li>
          ))}
        </ul>
      </nav>
      <div className="pt-8">{children}</div>
    </div>
  );
}

/** A link in a page's text, or in the place of its main action when that leads to another page. */
export const pageLink =
  "inline-flex items-center gap-1.5 rounded-xs text-sm font-medium text-accent-text underline underline-offset-[3px]";

export interface SettingsPageProps {
  title: string;
  /** One or two sentences: what is on this page and what it is for. */
  description?: ReactNode;
  /** The page's main action, a `Button`. */
  action?: ReactNode;
  children?: ReactNode;
}

/** A settings page: its heading, a sentence about it, its main action, and its content. */
export function SettingsPage({ title, description, action, children }: SettingsPageProps) {
  return (
    <>
      <header className="flex flex-wrap items-start justify-between gap-x-8 gap-y-4">
        <div className="max-w-[64ch] min-w-0 flex-1 basis-80">
          <PageHeading title={title} className="break-words" />
          {description != null && (
            <p className="mt-1.5 text-base text-pretty text-ink-muted">{description}</p>
          )}
        </div>
        {action}
      </header>
      <div className="mt-7">{children}</div>
    </>
  );
}

export interface SectionProps {
  title: string;
  description?: ReactNode;
  children: ReactNode;
}

/** One topic of a page that has several, under a heading of its own. */
export function Section({ title, description, children }: SectionProps) {
  const titleId = useId();
  return (
    <section
      aria-labelledby={titleId}
      className="border-t border-line py-8 first:border-t-0 first:pt-0 last:pb-0"
    >
      <h2 id={titleId} className="text-lg leading-tight font-semibold">
        {title}
      </h2>
      {description != null && (
        <p className="mt-1.5 max-w-[64ch] text-sm text-pretty text-ink-muted">{description}</p>
      )}
      <div className="mt-4">{children}</div>
    </section>
  );
}
