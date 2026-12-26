import { useRouter } from "@tanstack/react-router";
import { useEffect } from "react";

import { pageIdOf } from "@/features/tree";

import type { AppRouter } from "../router";

/**
 * How long a pointer or the focus has to rest on a link before its page is asked for: long enough
 * that a pointer on its way across the list asks for nothing, short enough to be ahead of a click.
 */
export const INTENT_AFTER_MS = 65;

const pagePath = /^\/w\/([^/]+)\/p\/([^/]+)$/;

/** The link that `target` is, is in, or holds: a row of the tree is not a link, but has one. */
function linkAt(target: EventTarget | null): HTMLAnchorElement | null {
  if (!(target instanceof Element)) return null;
  const near = target.closest("a[href], [role=treeitem]");
  if (near instanceof HTMLAnchorElement) return near;
  return near?.querySelector<HTMLAnchorElement>("a[href]") ?? null;
}

/** The workspace and the page a link of this app leads to, if it leads to a page. */
function pageAt(link: HTMLAnchorElement | null): { slug: string; pageRef: string } | null {
  if (link?.origin !== window.location.origin) return null;
  const [, slug, pageRef] = pagePath.exec(link.pathname) ?? [];
  if (slug === undefined || pageRef === undefined) return null;
  const params = { slug: decodeURIComponent(slug), pageRef: decodeURIComponent(pageRef) };
  return pageIdOf(params.pageRef) === null ? null : params;
}

/**
 * Asks for a page as soon as somebody points at a link to it or moves the focus there, wherever
 * the link is drawn: in the tree, in the breadcrumbs, in a list of pages. It loads the code of the
 * page screen and runs the route's loader, which asks for the page. So a click finds both there.
 * Whatever fails here is said by the screen, which asks again.
 */
export function watchPageIntent(router: AppRouter, root: Document = document): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let wanted: string | null = null;

  const intend = (event: Event) => {
    const params = pageAt(linkAt(event.target));
    const key = params === null ? null : `${params.slug}/${params.pageRef}`;
    if (key === wanted) return;
    clearTimeout(timer);
    wanted = key;
    if (params === null) return;
    timer = setTimeout(() => {
      void router.preloadRoute({ to: "/w/$slug/p/$pageRef", params }).catch(() => undefined);
    }, INTENT_AFTER_MS);
  };

  const stop = new AbortController();
  root.addEventListener("pointerover", intend, { signal: stop.signal });
  root.addEventListener("focusin", intend, { signal: stop.signal });
  return () => {
    stop.abort();
    clearTimeout(timer);
  };
}

/** `watchPageIntent` for as long as the shell is drawn. */
export function usePageIntent(): void {
  const router = useRouter();
  useEffect(() => watchPageIntent(router), [router]);
}
