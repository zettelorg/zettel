import { Link, useLocation, type LinkProps } from "@tanstack/react-router";
import { useEffect, useId, useRef, type ReactNode, type RefObject } from "react";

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
  const row = useRef<HTMLUListElement>(null);
  const path = useLocation({ select: ({ pathname }) => pathname });
  // On a narrow screen the row is wider than the window, and the open page's link may be out of
  // sight at its far end.
  useEffect(() => {
    const current = row.current?.querySelector('[aria-current="page"]');
    // The document of the tests cannot scroll an element.
    if (current != null && "scrollIntoView" in current) {
      current.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [path]);
  return (
    <div className="@container mx-auto w-full max-w-[62rem] px-gutter pt-6 pb-24 shell:pt-10">
      {/* Pulled out by the padding of a tab, so that its text starts where the page's does. */}
      <nav aria-labelledby={areaId} className="-mx-2.5 border-b border-line">
        <p id={areaId} className="mb-1 truncate px-2.5 text-sm font-medium text-ink-muted">
          {area}
        </p>
        <ul ref={row} className="-mb-px flex gap-1 overflow-x-auto">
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

/** A link in the middle of a sentence, which breaks where the sentence does. */
export const textLink = "rounded-xs font-medium text-accent-text underline underline-offset-[3px]";

export interface SettingsPageProps {
  title: string;
  /** One or two sentences: what is on this page and what it is for. */
  description?: ReactNode;
  /** The page's main action, a `Button`. */
  action?: ReactNode;
  children?: ReactNode;
}

/** The first control in the row that now stands where one was, or in the last row. */
function nextInList(
  place: { body: HTMLTableSectionElement; index: number } | null,
): HTMLElement | null {
  if (!place?.body.isConnected) return null;
  const next = place.body.rows[Math.min(place.index, place.body.rows.length - 1)];
  return next?.querySelector<HTMLElement>("button, a[href], [role='combobox']") ?? null;
}

/**
 * Gives focus a place to go when what had it is taken off the page: a row that was removed, the
 * button of a menu in it, a dialog whose opener is gone. Without this the next Tab would start at
 * the top of the document. Spread `watch` on the element `page` points to. It also hears the
 * dialogs the page opens, because React passes their events up to whoever rendered them.
 */
function useFocusKept(
  page: RefObject<HTMLElement | null>,
  fallback: () => HTMLElement | null | undefined,
) {
  // What had focus last, in the page or in one of its dialogs, and the row of a list it was in.
  const last = useRef<Element | null>(null);
  const row = useRef<{ body: HTMLTableSectionElement; index: number } | null>(null);
  const check = useRef<() => void>(() => undefined);
  useEffect(() => {
    check.current = () => {
      // After the browser and the dialog have settled where focus goes.
      requestAnimationFrame(() => {
        const lost = document.activeElement === document.body;
        // Gone, not left: somebody who clicks on nothing keeps their place.
        if (lost && last.current !== null && !last.current.isConnected) {
          last.current = null;
          // The row that takes the place of the one that went, so that a long list stays where
          // it is. Without one, the heading, and without scrolling up to it.
          (nextInList(row.current) ?? fallback())?.focus({ preventScroll: true });
        }
      });
    };
  });
  useEffect(() => {
    if (page.current === null) return;
    // A row can go without the page drawing itself again: only the list below it does.
    const observer = new MutationObserver(() => check.current());
    observer.observe(page.current, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [page]);
  return {
    onFocus: ({ target }: { target: Element }) => {
      last.current = target;
      const inRow = target.closest("tr");
      const body = inRow?.parentElement;
      if (inRow instanceof HTMLTableRowElement && body instanceof HTMLTableSectionElement) {
        row.current = { body, index: inRow.sectionRowIndex };
      } else if (page.current?.contains(target) === true) {
        // Somewhere else on the page. A dialog or a menu opened from a row keeps the row.
        row.current = null;
      }
    },
    onBlur: () => check.current(),
  };
}

/** A settings page: its heading, a sentence about it, its main action, and its content. */
export function SettingsPage({ title, description, action, children }: SettingsPageProps) {
  const page = useRef<HTMLDivElement>(null);
  const watch = useFocusKept(page, () => page.current?.querySelector("h1"));
  return (
    <div ref={page} {...watch}>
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
    </div>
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
