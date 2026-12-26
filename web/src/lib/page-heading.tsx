import { useRouter, useRouterState } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

const app = "Zettel";

/** The address whose heading last had its turn, per router. */
const announced = new WeakMap<object, string>();

export interface PageHeadingProps {
  /** The name of the screen. It is also the title of the window. */
  title: string;
  className?: string;
}

/**
 * The one `h1` of a screen. It names the window, and gets focus when a navigation leads to the
 * screen, so that a screen reader says where one has arrived and Tab goes on from there. It may
 * come late, once the data for it is loaded. On the first page of a visit focus stays put.
 */
export function PageHeading({ title, className }: PageHeadingProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  const router = useRouter();
  // The address whose screens are drawn, not the one a navigation is still on its way to.
  const path = useRouterState({ select: ({ resolvedLocation }) => resolvedLocation?.pathname });

  useEffect(() => {
    document.title = `${title} · ${app}`;
    return () => {
      document.title = app;
    };
  }, [title]);

  useEffect(() => {
    if (path === undefined) return;
    const before = announced.get(router);
    announced.set(router, path);
    if (before !== undefined && before !== path) heading.current?.focus();
  }, [path, router]);

  return (
    <h1
      ref={heading}
      tabIndex={-1}
      className={`text-h2 leading-tight font-bold tracking-title outline-none ${className ?? ""}`}
    >
      {title}
    </h1>
  );
}
