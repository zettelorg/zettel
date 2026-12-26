import { useParams } from "@tanstack/react-router";
import { Search } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import type { Favorite, PageId, RecentPage } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { SidebarSlot } from "@/app/sidebar-slot";
import { useFavourites, useNoteVisit, useRecent } from "@/features/home";
import { pageIdOf, useSpaces, useTree } from "@/features/tree";
import { modKey } from "@/lib/platform";
import { Icon, Kbd, sidebarRow } from "@/ui";

import { SwitcherModel, type Lists } from "./model";
import { closeSwitcher, openSwitcher, useSwitcherHotkey, useSwitcherOpening } from "./open-store";
import { openTitles } from "./open-titles";
import { SwitcherDialog } from "./SwitcherDialog";
import { Titles } from "./titles";
import { useActions } from "./use-actions";

const noVisits: readonly RecentPage[] = [];
const noFavourites: readonly Favorite[] = [];

/** The page in the address, if it is one the reader can open. */
function usePageOnScreen(has: (id: PageId) => boolean): PageId | null {
  const { pageRef } = useParams({ strict: false });
  const id = pageRef === undefined ? null : pageIdOf(pageRef);
  return id !== null && has(id) ? id : null;
}

/** Everything the switcher lists that is not typed, as the workspace holds it right now. */
function useLists(): Lists {
  const state = useTree();
  const spaces = useSpaces();
  const me = useMe().user_id;
  const recent = useRecent().list ?? noVisits;
  const favourites = useFavourites().list ?? noFavourites;
  const actions = useActions();
  const tree = state.status === "ready" ? state.tree : null;
  const complete = state.status === "ready" ? state.complete : true;
  const onScreen = usePageOnScreen((id) => tree?.byId.has(id) ?? false);
  return useMemo(
    () => ({
      sources: tree === null || spaces === undefined ? null : { tree, spaces, me },
      recent,
      favourites,
      actions,
      onScreen,
      complete,
    }),
    [tree, spaces, me, recent, favourites, actions, onScreen, complete],
  );
}

/** "Search" in the sidebar, for whoever does not know the key, and for a screen without keys. */
function SearchRow() {
  return (
    <button type="button" className={sidebarRow} onClick={openSwitcher}>
      <Icon icon={Search} />
      <span className="min-w-0 flex-1 truncate">Search</span>
      <Kbd className="pointer-coarse:hidden">{modKey()} K</Kbd>
    </button>
  );
}

function SwitcherOf() {
  useSwitcherHotkey();
  const { open, since } = useSwitcherOpening();
  const [titles] = useState(() => new Titles(openTitles));
  const [model] = useState(() => new SwitcherModel(titles));
  const lists = useLists();
  const tree = lists.sources?.tree;

  // After the first paint: the worker, the compiled matcher and the index hold nothing up.
  useEffect(() => titles.start(), [titles]);
  useEffect(() => model.connect(), [model]);
  useEffect(() => {
    if (tree !== undefined) titles.setTree(tree);
  }, [titles, tree]);
  useEffect(() => {
    titles.setPersonal(lists.recent, lists.favourites);
  }, [titles, lists.recent, lists.favourites]);
  useEffect(() => {
    model.setLists(lists);
  }, [model, lists]);
  // It belongs to the screen it was opened on.
  useEffect(() => closeSwitcher, []);
  useNoteVisit(lists.onScreen);

  return (
    <>
      <SidebarSlot place="actions">
        <SearchRow />
      </SidebarSlot>
      <SwitcherDialog model={model} open={open} since={since} onClose={closeSwitcher} />
    </>
  );
}

/**
 * The quick switcher of the workspace on screen: its key, its row in the sidebar, and the dialog.
 * It reads the pages of the workspace, so it is rendered below `PagesLayout`. Another workspace
 * gets another one, with its own titles.
 */
export function Switcher() {
  const { id } = useWorkspace();
  return <SwitcherOf key={id} />;
}
