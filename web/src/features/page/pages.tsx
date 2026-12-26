import { useQuery } from "@tanstack/react-query";
import { useParams, useRouter } from "@tanstack/react-router";
import { useEffect, useState } from "react";

import type { PageId, PageNode, PageState } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { TopbarSlot } from "@/app/topbar-slot";
import { Failures } from "@/features/settings";
import { atLeastLevel, pageQuery, ShareButton, type Asked } from "@/features/sharing";
import { pageIdOf, pageRef, useTree, useWorkspaceEvents } from "@/features/tree";
import { Skeleton } from "@/ui";

import { PageHeader } from "./header";
import { Missing } from "./missing";
import { PageMenu } from "./page-menu";
import { Subpages } from "./subpages";
import { Breadcrumbs } from "./topbar";
import { TrashedBanner } from "./trashed";
import { usePageMenu } from "./use-page-menu";
import { useVisit } from "./use-visit";
import { pageView } from "./view";

/** How long a title has to rest before the address follows it. */
const ADDRESS_FOLLOWS_AFTER_MS = 1000;

/** The column of a page: as wide as a line of text reads well, with the page's margin around it. */
const column =
  "mx-auto w-full max-w-[calc(var(--measure)+2*var(--page-gutter))] px-gutter pt-8 pb-24 shell:pt-14";

/**
 * Keeps the address in step with the title, which it holds for people to read: once the title has
 * rested, the address is replaced by the one of the title as it is now. The page stays the same,
 * so nothing is loaded and nothing moves.
 */
function useAddressOf(node: PageNode, address: string): void {
  const router = useRouter();
  const { slug } = useWorkspace();
  const wanted = pageRef(node);
  useEffect(() => {
    if (wanted === address) return undefined;
    const timer = setTimeout(() => {
      void router.navigate({
        to: "/w/$slug/p/$pageRef",
        params: { slug, pageRef: wanted },
        replace: true,
      });
    }, ADDRESS_FOLLOWS_AFTER_MS);
    return () => clearTimeout(timer);
  }, [router, slug, wanted, address]);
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
  return (
    <>
      <TopbarSlot>
        <Breadcrumbs node={node} />
        <ShareButton page={node.id} />
        <PageMenu node={node} menu={menu} />
      </TopbarSlot>
      <article className={column}>
        <Failures of={menu.favorite.change.failures} />
        <PageHeader node={node} editable={editable} />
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
 * for the other. Once neither knows the page, nothing of it is drawn, and when the workspace says
 * that it was taken away, the screen closes to "not found" in the same moment.
 */
function PageOf({ id, address }: { id: PageId; address: string }) {
  const workspace = useWorkspace();
  const tree = useTree();
  const asked = useQuery(pageQuery(workspace.id, id));
  useVisit(workspace.id, id);
  // Said on the workspace's own connection: the page closes at once, and waits for no answer.
  const [taken, setTaken] = useState(false);
  useWorkspaceEvents((event) => {
    if (event.type === "pages_removed" && event.page_ids.includes(id)) setTaken(true);
  });
  const node = tree.status === "ready" ? tree.tree.byId.get(id) : undefined;
  const view = pageView({ id, node, asked, taken });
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
