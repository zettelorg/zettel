import { useQuery } from "@tanstack/react-query";
import { useLocation, useParams, useRouter } from "@tanstack/react-router";
import { lazy, Suspense, useEffect, useRef, useState, type RefObject } from "react";

import type { Page, PageId, PageNode, PageState, UserId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { TopbarSlot } from "@/app/topbar-slot";
import { PageBody, useSaveState, type Maker } from "@/editor";
import { Backlinks } from "@/features/backlinks";
import { CommentsButton, PageComments, usePageComments } from "@/features/comments";
import { PageHistory } from "@/features/history";
import { PageProperties } from "@/features/properties";
import { Recovery } from "@/features/recovery";
import { Failures } from "@/features/settings";
import {
  atLeastLevel,
  offersSharing,
  pageQuery,
  ShareButton,
  type Asked,
} from "@/features/sharing";
import { PageTags } from "@/features/tags";
import { useTextHelp } from "@/features/text-help";
import { mentionIn, pageIdOf, pageRef, useInTree, useTree } from "@/features/tree";
import { Skeleton, VisuallyHidden } from "@/ui";

import { focusStill } from "@/lib/focus";
import { usePageDirectory } from "./directory";
import { Edited } from "./edited";
import { PageHeader } from "./header";
import { usePageLinks } from "./links";
import { PagePresence, SaveIndicator } from "./live";
import { Missing } from "./missing";
import { PageMenu } from "./page-menu";
import { Subpages } from "./subpages";
import { Breadcrumbs, PublicBadge } from "./topbar";
import { TrashedBanner } from "./trashed";
import { usePageMenu } from "./use-page-menu";
import { useVisit } from "./use-visit";
import { pageView, type PageView } from "./view";

const databaseParts = () => import("./database-parts");
const DatabasePage = lazy(async () => ({ default: (await databaseParts()).DatabasePage }));
const TextDatabases = lazy(async () => ({ default: (await databaseParts()).TextDatabases }));

/** How long a title has to rest before the address follows it. */
const ADDRESS_FOLLOWS_AFTER_MS = 1000;

/** The column of a page: as wide as a line of text reads well, with the page's margin around it. */
const column =
  "mx-auto w-full max-w-[calc(var(--measure)+2*var(--page-gutter))] px-gutter pt-8 pb-24 shell:pt-14";

/** The same for a database, whose columns take all the room that there is. */
const wide = "w-full px-gutter pt-8 pb-24 shell:pt-10";

/**
 * Keeps the address in step with the title, which it holds for people to read: once the title has
 * rested, the address is replaced by the one of the title as it is now. The page stays the same,
 * so nothing is loaded and nothing moves.
 *
 * Not while the person is on their way to another screen: replacing the address then would be a
 * navigation of its own, back to this page, and theirs would be dropped. It waits and looks again.
 *
 * Nobody is leaving, so nothing that holds a person back is asked (`ignoreBlocker`): a dialog
 * with a link that is shown once would take the new address for somebody going away, ask whether
 * to give the link up, and keep the address from ever following.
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
        ignoreBlocker: true,
      });
    };
    timer = setTimeout(follow, ADDRESS_FOLLOWS_AFTER_MS);
    return () => clearTimeout(timer);
  }, [router, slug, wanted, address]);
}

/** How an open page stands to its reader: in the trash, to read only, or to change. */
type Standing = "trashed" | "readable" | "editable";

function standingOf(view: PageView): Standing | null {
  if (view.status !== "open") return null;
  if (view.state.state === "trashed") return "trashed";
  return atLeastLevel(view.node.level, "edit") ? "editable" : "readable";
}

/** What happened to a page that stood one way and now stands another, in a sentence. */
function becameWords(was: Standing, now: Standing): string {
  if (now === "trashed") return "This page was moved to the trash.";
  if (was === "trashed") return "This page was restored from the trash.";
  return now === "editable" ? "You can change this page now." : "You can only read this page now.";
}

/**
 * What follows when an open page changes how it stands to its reader, whoever did it: it goes to
 * the trash or comes back, or the reader may no longer change it, or may again. The head of the
 * page is drawn anew then, and what had the focus, a button that was pressed or the title that
 * was being typed, is gone with the old one. So the focus, if it was on something that went, is
 * put on the heading, and a line that only a screen reader gets says what happened: somebody who
 * cannot see the banner or the missing caret would not know. `standing` is `null` while nothing
 * is known of the page, which is how many such changes begin. The result is that line, or `null`
 * while nothing has happened.
 */
function useBecame(standing: Standing | null, frame: RefObject<HTMLElement | null>): string | null {
  const [was, setWas] = useState(standing);
  const [became, setBecame] = useState<{ words: string; count: number } | null>(null);
  if (standing !== null && was !== standing) {
    setWas(standing);
    if (was !== null) {
      setBecame({ words: becameWords(was, standing), count: (became?.count ?? 0) + 1 });
    }
  }
  useEffect(() => {
    if (became === null || document.activeElement !== document.body) return;
    focusStill(frame.current?.querySelector<HTMLElement>("h1"));
  }, [became, frame]);
  return became?.words ?? null;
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

/**
 * Who made the page, as its own answer says. `null` while only the tree has told of it: the tree
 * does not say who made a page.
 */
function makerOf(page: Page | undefined, me: UserId): Maker | null {
  if (page === undefined) return null;
  return page.created_by?.user_id === me ? "me" : "another";
}

interface LivePageProps {
  node: PageNode;
  maker: Maker | null;
}

function LivePage({ node, maker }: LivePageProps) {
  const editable = atLeastLevel(node.level, "edit");
  const menu = usePageMenu(node);
  const workspace = useWorkspace();
  const pages = usePageDirectory(node.id);
  const links = usePageLinks(node.id);
  // The older versions are for whoever may edit the page. Nobody else is shown a way to them.
  const [history, setHistory] = useState(false);
  const openHistory = () => setHistory(true);
  // It closes when the right goes, and does not come back by itself when that does.
  if (history && !editable) setHistory(false);
  const save = useSaveState(node.id);
  const comments = usePageComments(node, false);
  const talk = <PageComments node={node} pages={pages} trashed={false} comments={comments} />;
  const help = useTextHelp(node.id);
  // The panel beside the page has room for one thing.
  const beside = {
    isTaken: comments.panel.is !== "closed",
    onBeside: () => comments.show({ is: "closed" }),
  };
  const mention = mentionIn(useLocation({ select: ({ hash }) => hash }));
  return (
    <>
      <TopbarSlot>
        <Breadcrumbs node={node} />
        <SaveIndicator page={node.id} writes={editable} />
        <Edited node={node} onHistory={editable ? openHistory : null} />
        <PagePresence page={node.id} />
        {/* The node that the row of the tree draws its mark from: the two cannot differ. */}
        {node.is_public && <PublicBadge besideShare={offersSharing(workspace.role)} />}
        <CommentsButton page={node.id} comments={comments} />
        <ShareButton page={node.id} isPublic={node.is_public} />
        <PageMenu node={node} menu={menu} onHistory={openHistory} />
      </TopbarSlot>
      {history && editable && <PageHistory node={node} onClose={() => setHistory(false)} />}
      <article className={node.kind === "database" ? wide : column}>
        <Failures of={menu.favorite.failures} />
        <PageHeader node={node} editable={editable} />
        <PageTags page={node.id} editable={editable} />
        <PageProperties node={node} editable={editable} isQuiet={node.kind === "database"} />
        {node.kind === "page" && talk}
        {node.kind === "database" && (
          <>
            <div className="mt-6 mb-8">
              <Suspense>
                <DatabasePage node={node} editable={editable} {...beside} />
              </Suspense>
            </div>
            {/* The rows come first: they are what a database is opened for. */}
            {talk}
          </>
        )}
        {/* The code of the editor is fetched when a page is first asked for. Until it is there,
            nothing stands in its place: its own skeleton follows at once. */}
        <Suspense>
          <PageBody
            workspace={workspace.id}
            page={node.id}
            level={node.level}
            pages={pages}
            links={links}
            comments={comments.text}
            help={help}
            databases={(places) => (
              <Suspense>
                <TextDatabases places={places} page={node.id} editable={editable} beside={beside} />
              </Suspense>
            )}
            maker={maker}
            mention={mention}
          />
        </Suspense>
        {/* The editor says that the text cannot be read. What can be done about it follows. */}
        {save.is === "stopped" && save.why === "unreadable" && (
          <Suspense>
            <Recovery page={node.id} level={node.level} unsent={save.unsent} />
          </Suspense>
        )}
        {/* What is in a database is one of its rows, and is up there. */}
        {node.kind === "page" && <Subpages node={node} editable={editable} />}
        <Backlinks page={node.id} />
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
  // What was said about the page is still to be read. Nothing is written on a page in the trash.
  const comments = usePageComments(node, true);
  return (
    <>
      <TopbarSlot>
        <Breadcrumbs node={node} />
        <CommentsButton page={node.id} comments={comments} />
      </TopbarSlot>
      <article className={column}>
        <TrashedBanner node={node} state={state} asked={asked} />
        <PageHeader node={node} editable={false} />
        <PageTags page={node.id} editable={false} />
        <PageProperties node={node} editable={false} />
        <PageComments node={node} pages={null} trashed comments={comments} />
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
  maker: Maker | null;
}

function OpenPage({ node, state, asked, address, maker }: OpenPageProps) {
  useAddressOf(node, address);
  switch (state.state) {
    case "live":
      return <LivePage node={node} maker={maker} />;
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
  useInTree(id);
  const asked = useQuery(pageQuery(workspace.id, id));
  const maker = makerOf(asked.data, useMe().user_id);
  useVisit(workspace.id, id);
  const node = tree.status === "ready" ? tree.tree.byId.get(id) : undefined;
  const view = pageView({ id, node, asked });
  const frame = useRef<HTMLDivElement>(null);
  const became = useBecame(standingOf(view), frame);
  return (
    <div ref={frame} className="contents">
      {/* There from the start, so that what is put into it later is read out. */}
      <VisuallyHidden>
        <span role="status">{became}</span>
      </VisuallyHidden>
      <PageIn view={view} asked={asked} id={id} address={address} maker={maker} />
    </div>
  );
}

interface PageInProps {
  view: PageView;
  asked: Asked;
  id: PageId;
  address: string;
  maker: Maker | null;
}

function PageIn({ view, asked, id, address, maker }: PageInProps) {
  switch (view.status) {
    case "loading":
      return <Unknown />;
    case "missing":
      return <Missing id={id} address={address} />;
    case "failed":
      // The screen that stands in for one that could not be loaded says it, and tries again.
      throw view.error;
    case "open":
      return (
        <OpenPage
          node={view.node}
          state={view.state}
          asked={asked}
          address={address}
          maker={maker}
        />
      );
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
