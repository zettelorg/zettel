import { useRouter, useRouterState } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import { leadThere, focusStill } from "./focus";

const app = "Zettel";

/** What the heading of each router last announced: an address, or what a screen said it shows. */
const announced = new WeakMap<object, string>();

/** What the heading showed that had the focus when it was taken down, per router. */
const held = new WeakMap<object, string>();

/** How large the heading is drawn. */
const sizes = {
  /** The name of a screen of the app. */
  screen: "text-h2 leading-tight",
  /** The title of a page of the person's own writing. */
  page: "text-h1 leading-[1.15] shell:text-title",
} as const;

/** How a heading of each size is drawn, for a heading that is drawn without a router around it. */
export const headingLook = (size: keyof typeof sizes): string =>
  `${sizes[size]} font-bold tracking-title outline-none`;

export interface PageHeadingProps {
  /** The name of the screen. It is also the title of the window. */
  title: string;
  /**
   * What the heading holds when that is more than its name, as a title that can be typed over.
   * The heading is then called `title` all the same.
   */
  children?: ReactNode;
  /**
   * What the screen shows, for a screen whose address can change under it: a page keeps its turn
   * when it is renamed and its address follows the new title. Without it the address decides.
   */
  place?: string;
  /** What takes focus on arrival in place of the heading: the field of a page without a title. */
  arrival?: RefObject<HTMLElement | null> | undefined;
  size?: keyof typeof sizes;
  className?: string;
}

/**
 * The one `h1` of a screen. It names the window, and gets focus when a navigation leads to the
 * screen, so that a screen reader says where one has arrived and Tab goes on from there. It may
 * come late, once the data for it is loaded. On the first page of a visit focus stays put.
 *
 * The window is named after the heading only while the heading is drawn: when it goes, as it does
 * when a page is taken away from the reader, the window is called by the app's name again.
 */
export function PageHeading({
  title,
  children,
  place,
  arrival,
  size = "screen",
  className,
}: PageHeadingProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  const router = useRouter();
  // The address whose screens are drawn, not the one a navigation is still on its way to.
  const path = useRouterState({ select: ({ resolvedLocation }) => resolvedLocation?.pathname });
  const here = place ?? path;

  useEffect(() => {
    document.title = `${title} · ${app}`;
    return () => {
      document.title = app;
    };
  }, [title]);

  // Before the heading is taken down, while it is still in the page: whether it has the focus.
  useLayoutEffect(() => {
    const element = heading.current;
    return () => {
      if (here !== undefined && document.activeElement === element) held.set(router, here);
    };
  }, [here, router]);

  useEffect(() => {
    if (here === undefined) return;
    const before = announced.get(router);
    announced.set(router, here);
    const target = arrival?.current ?? heading.current;
    if (before !== undefined && before !== here) {
      focusStill(target);
      // What scrolls is the same for every screen: the new one begins where it begins.
      leadThere(target);
    }
    // A screen can be drawn anew in place, as the one for "not found" is when a navigation comes
    // to rest under it. Its heading had the focus, and the focus would be left nowhere: the new
    // heading takes it back, without moving the page.
    else if (held.get(router) === here && document.activeElement === document.body) {
      focusStill(heading.current);
    }
    held.delete(router);
  }, [here, router, arrival]);

  return (
    <h1
      ref={heading}
      tabIndex={-1}
      aria-label={children === undefined ? undefined : title}
      className={`${headingLook(size)} ${className ?? ""}`}
    >
      {children ?? title}
    </h1>
  );
}
