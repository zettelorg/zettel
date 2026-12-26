import { useQuery } from "@tanstack/react-query";
import { useParams, useRouter } from "@tanstack/react-router";
import { Suspense, useEffect, useRef, useState, type RefObject } from "react";

import type { PageId, PageNode, PageState } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { TopbarSlot } from "@/app/topbar-slot";
import { PageBody } from "@/editor";
import { Failures } from "@/features/settings";
import { atLeastLevel, pageQuery, ShareButton, type Asked } from "@/features/sharing";
import { pageIdOf, pageRef, useTree } from "@/features/tree";
import { Skeleton, VisuallyHidden } from "@/ui";

import { usePageDirectory } from "./directory";
import { PageHeader } from "./header";
import { PagePresence, SaveIndicator } from "./live";
import { Missing } from "./missing";
import { PageMenu } from "./page-menu";
import { Subpages } from "./subpages";
import { Breadcrumbs } from "./topbar";
import { TrashedBanner } from "./trashed";
import { usePageMenu } from "./use-page-menu";
import { useVisit } from "./use-visit";
import { pageView, type PageView } from "./view";

/** How long a title has to rest before the address follows it. */
const ADDRESS_FOLLOWS_AFTER_MS = 1000;

/** The column of a page: as wide as a line of text reads well, with the page's margin around it. */
const column =
  "mx-auto w-full max-w-[calc(var(--measure)+2*var(--page-gutter))] px-gutter pt-8 pb-24 shell:pt-14";

/**
 * Keeps the address in step with the title, which it holds for people to read: once the title has
 * rested, the address is replaced by the one of the title as it is now. The page stays the same,
 * so nothing is loaded and nothing moves.
 *
 * Not while the person is on their way to another screen: replacing the address then would be a
 * navigation of its own, back to this page, and theirs would be dropped. It waits and looks again.
 */
function useAddressOf(node: PageNode, address: string): void {
  const router = useRouter();
  const { slug } = useWorkspace();
  const wanted = pageRef(node);
  useEffect(() => {
    if (wanted === address) return undefined;
    let timer: ReturnType<typeof setTimeout>;
    const follow = () => {
      const { status, location, resolvedLocation } = router.state;
      if (status === "pending" || location.pathname !== resolvedLocation?.pathname) {
        timer = setTimeout(follow, ADDRESS_FOLLOWS_AFTER_MS);
        return;
      }
      void router.navigate({
        to: "/w/$slug/p/$pageRef",
        params: { slug, pageRef: wanted },
        replace: true,
      });
    };
    timer = setTimeout(follow, ADDRESS_FOLLOWS_AFTER_MS);
    return () => clearTimeout(timer);
  }, [router, slug, wanted, address]);
}

const becameWords = {
  live: "This page was restored from the trash.",
  trashed: "This page was moved to the trash.",
} as const satisfies Record<PageState["state"], string>;

/**
 * What follows when an open page goes to the trash or comes back from it, whoever did it. The
 * head of the page is drawn anew then, and the button that was pressed is gone with the old one.
 * So the focus, if it was on something that went, is put on the heading, and a line that only a
 * screen reader gets says what happened: somebody who cannot see the banner would not know.
 * `state` is `null` while nothing is known of the page, which is how every such change begins.
 * The result is that line, or `null` while nothing has happened.
 */
function useBecame(
  state: PageState["state"] | null,
  frame: RefObject<HTMLElement | null>,
): string | null {
  const [was, setWas] = useState(state);
  const [became, setBecame] = useState<string | null>(null);
  if (state !== null && was !== state) {
    setWas(state);
    if (was !== null) setBecame(becameWords[state]);
  }
  useEffect(() => {
    if (became === null || document.activeElement !== document.body) return;
    frame.current?.querySelector<HTMLElement>("h1")?.focus();
  }, [became, frame]);
  return became;
}

/** In place of a page nothing is known of yet. It is drawn only when the answer takes a while. */
function Unknown() {
  return (
    <div role="status" aria-label="Loading the page" aria-busy="true" className={column}>
      <Skeleton shape="block" className="mb-4 size-11" />
      <Skeleton shape="block" className="h-10 w-3/5" />
      <Skeleton className="mt-5 w-32" />
    </div>
  );
}

function LivePage({ node }: { node: PageNode }) {
  const editable = atLeastLevel(node.level, "edit");
  const menu = usePageMenu(node);
  const workspace = useWorkspace();
  const pages = usePageDirectory(node.id);
  return (
    <>
      <TopbarSlot>
        <Breadcrumbs node={node} />
        <SaveIndicator page={node.id} />
        <PagePresence page={node.id} />
        <ShareButton page={node.id} />
        <PageMenu node={node} menu={menu} />
      </TopbarSlot>
      <article className={column}>
        <Failures of={menu.favorite.failures} />
        <PageHeader node={node} editable={editable} />
        {/* The code of the editor is fetched when a page is first asked for. Until it is there,
            nothing stands in its place: its own skeleton follows at once. */}
        <Suspense>
          <PageBody workspace={workspace.id} page={node.id} level={node.level} pages={pages} />
        </Suspense>
        <Subpages node={node} editable={editable} />
      </article>
    </>
  );
}

interface TrashedPageProps {
  node: PageNode;
  state: Extract<PageState, { state: "trashed" }>;
  asked: Asked;
}

function TrashedPage({ node, state, asked }: TrashedPageProps) {
  return (
    <>
      <TopbarSlot>
        <Breadcrumbs node={node} />
      </TopbarSlot>
      <article className={column}>
        <TrashedBanner node={node} state={state} asked={asked} />
        <PageHeader node={node} editable={false} />
      </article>
    </>
  );
}

interface OpenPageProps {
  node: PageNode;
  state: PageState;
  asked: Asked;
  /** The part of the address that stands for the page. */
  address: string;
}

function OpenPage({ node, state, asked, address }: OpenPageProps) {
  useAddressOf(node, address);
  switch (state.state) {
    case "live":
      return <LivePage node={node} />;
    case "trashed":
      return <TrashedPage node={node} state={state} asked={asked} />;
  }
}

/**
 * One page. What is drawn comes from the tree first, which is in the browser already, and from
 * the page's own answer when that is there: the two are asked for side by side, and neither waits
 * for the other. Once neither knows the page, nothing of it is drawn until the server has said
 * what became of it: in the trash, or gone.
 */
function PageOf({ id, address }: { id: PageId; address: string }) {
  const workspace = useWorkspace();
  const tree = useTree();
  const asked = useQuery(pageQuery(workspace.id, id));
  useVisit(workspace.id, id);
  const node = tree.status === "ready" ? tree.tree.byId.get(id) : undefined;
  const view = pageView({ id, node, asked });
  const frame = useRef<HTMLDivElement>(null);
  const became = useBecame(view.status === "open" ? view.state.state : null, frame);
  return (
    <div ref={frame} className="contents">
      {/* There from the start, so that what is put into it later is read out. */}
      <VisuallyHidden>
        <span role="status">{became}</span>
      </VisuallyHidden>
      <PageIn view={view} asked={asked} id={id} address={address} />
    </div>
  );
}

interface PageInProps {
  view: PageView;
  asked: Asked;
  id: PageId;
  address: string;
}

function PageIn({ view, asked, id, address }: PageInProps) {
  switch (view.status) {
    case "loading":
      return <Unknown />;
    case "missing":
      return <Missing id={id} address={address} />;
    case "failed":
      // The screen that stands in for one that could not be loaded says it, and tries again.
      throw view.error;
    case "open":
      return <OpenPage node={view.node} state={view.state} asked={asked} address={address} />;
  }
}

/** `/w/$slug/p/$pageRef`: one page of a workspace. */
export function PageScreen() {
  const { pageRef: address = "" } = useParams({ strict: false });
  const id = pageIdOf(address);
  if (id === null) return <Missing id={null} address={address} />;
  // Another page starts anew: nothing typed or opened for one page is carried over to the next.
  return <PageOf key={id} id={id} address={address} />;
}
