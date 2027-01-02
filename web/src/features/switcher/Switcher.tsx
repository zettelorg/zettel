import { useParams } from "@tanstack/react-router";
import { Search } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import type { Favorite, PageId, RecentPage, WorkspaceSummary } from "@/api/types";
import { wakeQuery } from "@/api/meaning";
import { useMe, useSessionEnded, useWorkspace, WorkspaceScope } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { TopbarSlot } from "@/app/topbar-slot";
import { useFavourites, useRecent } from "@/features/home";
import { SimilarPages, TextHits, useKnown } from "@/features/search";
import {
  called,
  pageIdOf,
  useSpaces,
  useTree,
  useWorkspaceEvents,
  WorkspacePages,
} from "@/features/tree";
import { modKey } from "@/lib/platform";
import { Icon, IconButton, Kbd, sidebarRow } from "@/ui";

import { SwitcherModel, type Lists } from "./model";
import { closeSwitcher, openSwitcher, useSwitcherDrawn, useSwitcherOpening } from "./open-store";
import { openTitles } from "./open-titles";
import { SwitcherDialog } from "./SwitcherDialog";
import { Titles } from "./titles";
import { useActions, useOffers } from "./use-actions";

const noVisits: readonly RecentPage[] = [];
const noFavourites: readonly Favorite[] = [];

/** The page in the address, if it is one the reader can open. */
function usePageOnScreen(has: (id: PageId) => boolean): PageId | null {
  const { pageRef } = useParams({ strict: false });
  const id = pageRef === undefined ? null : pageIdOf(pageRef);
  return id !== null && has(id) ? id : null;
}

/** Everything the switcher lists that is not typed, as the workspace holds it right now. */
function useLists(text: string): Lists {
  const state = useTree();
  const spaces = useSpaces();
  const me = useMe().user_id;
  const recent = useRecent().list ?? noVisits;
  const favourites = useFavourites().list ?? noFavourites;
  const tree = state.status === "ready" ? state.tree : null;
  const complete = state.status === "ready" ? state.complete : true;
  const onScreen = usePageOnScreen((id) => tree?.byId.has(id) ?? false);
  const actions = useActions(onScreen);
  const offers = useOffers(onScreen);
  const sources = useMemo(
    () => (tree === null || spaces === undefined ? null : { tree, spaces, me }),
    [tree, spaces, me],
  );
  const known = useKnown(sources, onScreen, text);
  return useMemo(
    () => ({
      sources,
      recent,
      favourites,
      actions,
      offers,
      onScreen,
      complete,
      known,
    }),
    [sources, recent, favourites, actions, offers, onScreen, complete, known],
  );
}

/**
 * "Search" in the sidebar, for whoever does not know the key, and on a narrow screen in the top
 * bar as well, where the sidebar is a drawer that would take a tap of its own.
 */
function SearchButtons({ disabled }: { disabled: boolean }) {
  return (
    <>
      <SidebarSlot place="actions">
        <button type="button" className={sidebarRow} disabled={disabled} onClick={openSwitcher}>
          <Icon icon={Search} />
          <span className="min-w-0 flex-1 truncate">Search</span>
          <Kbd className="pointer-coarse:hidden">{modKey()} K</Kbd>
        </button>
      </SidebarSlot>
      <TopbarSlot>
        <IconButton
          icon={Search}
          label="Search"
          className="shell:hidden"
          disabled={disabled}
          onClick={openSwitcher}
        />
      </TopbarSlot>
    </>
  );
}

function SwitcherOf({ buttons }: { buttons: boolean }) {
  useSwitcherDrawn();
  const { open, since } = useSwitcherOpening();
  const client = useQueryClient();
  const { id } = useWorkspace();
  const [titles] = useState(() => new Titles(openTitles));
  const [texts] = useState(() => new TextHits(client, id));
  const [near] = useState(() => new SimilarPages(client, id));
  const [model] = useState(() => new SwitcherModel(titles, undefined, texts, near));
  useWorkspaceEvents((event) => {
    texts.heard(event);
    near.heard(event);
  });
  // The text decides what is asked for: tags and people only once a filter names them.
  const text = useSyncExternalStore(model.subscribe, () => model.view().text);
  const lists = useLists(text);
  const tree = lists.sources?.tree;
  const here = useMemo(() => {
    const page = lists.onScreen === null ? undefined : tree?.byId.get(lists.onScreen);
    const below =
      page === undefined ? [] : (tree?.childrenOf({ in: "page", page_id: page.id }) ?? []);
    return page === undefined || below.length === 0 ? null : { id: page.id, name: called(page) };
  }, [tree, lists.onScreen]);

  // After the first paint: the worker, the compiled matcher and the index hold nothing up.
  useEffect(() => titles.start(), [titles]);
  useEffect(() => model.connect(), [model]);
  useEffect(() => () => texts.close(), [texts]);
  useEffect(() => {
    if (tree !== undefined) titles.setTree(tree);
  }, [titles, tree]);
  useEffect(() => {
    titles.setPersonal(lists.recent, lists.favourites);
  }, [titles, lists.recent, lists.favourites]);
  useEffect(() => {
    model.setLists(lists);
  }, [model, lists]);
  // Without a session that the server accepts nothing is searched: what the page still shows
  // is to read, and the dialog that asks to sign in is the only thing to use.
  const ended = useSessionEnded();
  useEffect(() => {
    if (ended && open) closeSwitcher();
  }, [ended, open]);

  // A model on another computer that nobody has used for a while is loaded again until something is typed. Without one the
  // server is asked nothing here.
  const { searched_elsewhere: elsewhere } = useMe();
  useEffect(() => {
    if (open && !ended && elsewhere) void client.query(wakeQuery(id)).catch(() => undefined);
  }, [client, id, open, ended, elsewhere]);

  return (
    <>
      {buttons && <SearchButtons disabled={ended} />}
      <SwitcherDialog
        model={model}
        here={here}
        open={open && !ended}
        since={since}
        onClose={closeSwitcher}
      />
    </>
  );
}

/**
 * The quick switcher of the workspace on screen: its key, its row in the sidebar, and the dialog.
 * It reads the pages of the workspace, so it is rendered below `PagesLayout`. Another workspace
 * gets another one, with its own titles.
 */
export function Switcher({ buttons = true }: { buttons?: boolean }) {
  const { id } = useWorkspace();
  return <SwitcherOf key={id} buttons={buttons} />;
}

/**
 * The quick switcher on a screen that is in no workspace, as those of the account are: it finds
 * the pages of `workspace`, which it reads for as long as it is drawn, and leaves the screen
 * alone until something is chosen.
 */
export function AwaySwitcher({ workspace }: { workspace: WorkspaceSummary }) {
  return (
    <WorkspaceScope value={workspace}>
      <WorkspacePages leave={false}>
        <Switcher buttons={false} />
      </WorkspacePages>
    </WorkspaceScope>
  );
}
