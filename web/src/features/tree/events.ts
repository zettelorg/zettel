import type { QueryClient } from "@tanstack/react-query";

import { openWorkspaceEvents, type EventHandlers } from "@/api/events";
import { keys } from "@/api/keys";
import type { PageId, WorkspaceEvent, WorkspaceId } from "@/api/types";

import { PATIENCE } from "@/lib/patience";
import { favoritesQuery, recentQuery } from "./queries";
import type { TreeStore } from "./store";

/** Why a workspace is over for the person: they were taken out of it, or it was deleted. */
export type WorkspaceEnd = "removed" | "deleted";

/** Why the socket ended for good: the workspace is over for the person, or their session is. */
export type SocketEnd = WorkspaceEnd | "signed_out";

const unseen = () => undefined;

/** Settles when `work` does, in whichever way, and after `ms` at the latest. */
function atMost(ms: number, work: Promise<unknown>): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    const done = () => {
      clearTimeout(timer);
      resolve();
    };
    work.then(done, done);
  });
}

/**
 * Asks again for the favourites and the recent pages. They are kept whether or not a screen shows
 * them, since the switcher reads them without asking. Whoever shows one shows a failure too.
 */
export function askPersonal(client: QueryClient, workspace: WorkspaceId): void {
  void client.invalidateQueries({ queryKey: keys.favorites(workspace) });
  void client.invalidateQueries({ queryKey: keys.recent(workspace) });
  void client.query(favoritesQuery(workspace)).catch(unseen);
  void client.query(recentQuery(workspace)).catch(unseen);
}

/** Forgets what is kept about pages that are gone for the reader, in every list that names them. */
export function forgetPages(client: QueryClient, workspace: WorkspaceId, ids: readonly PageId[]) {
  const gone = new Set(ids);
  for (const id of gone) {
    client.removeQueries({ queryKey: keys.page(workspace, id) });
    client.removeQueries({ queryKey: keys.access(workspace, id) });
    client.removeQueries({ queryKey: keys.pageInvites(workspace, id) });
    client.removeQueries({ queryKey: keys.pageTags(workspace, id) });
    client.removeQueries({ queryKey: keys.pageProperties(workspace, id) });
    // If it was a database: its columns, its views and its rows.
    client.removeQueries({ queryKey: keys.database(workspace, id) });
  }
  const without = <Entry extends { page_id: PageId }>(list: Entry[] | undefined) =>
    list?.filter(({ page_id }) => !gone.has(page_id));
  client.setQueryData(recentQuery(workspace).queryKey, without);
  client.setQueryData(favoritesQuery(workspace).queryKey, without);
}

/**
 * What each event of the workspace's socket does to what this browser holds. The tree is first
 * read after `ready`, when the server is already listening for changes, so none falls in between.
 */
function handlers(
  client: QueryClient,
  workspace: WorkspaceId,
  store: TreeStore,
  onEnd: (why: SocketEnd) => void,
): EventHandlers {
  const outdated = (queryKey: readonly unknown[], exact = false) =>
    void client.invalidateQueries({ queryKey, exact });
  // A page that changed, came or went may be a row, with another title or in another database
  // than before. The tree does not hold the rows, so every database that is shown asks for its own.
  const rowsOutdated = () => outdated(keys.databases(workspace));
  // What is kept next to the tree is asked for whether or not a screen shows it: the switcher
  // reads it without asking. Whoever shows one of them shows a failure too.
  const askFavorites = () => void client.query(favoritesQuery(workspace)).catch(unseen);
  const askRecent = () => void client.query(recentQuery(workspace)).catch(unseen);
  /**
   * Asks who is signed in, and in which role: a role that changed is told by nothing else. It is
   * done when the answer is there, and is not waited for longer than any other answer. A question
   * that is already on its way is replaced, because it was asked before the change and may be
   * answered with what was true then. Whoever waited for it gets the new answer (`latestSession`).
   */
  const askSession = () => atMost(PATIENCE, client.invalidateQueries({ queryKey: keys.session }));
  /** Everything of the workspace but the tree is asked for anew. */
  const allElse = () => {
    outdated(keys.workspace(workspace));
    askFavorites();
    askRecent();
  };
  /**
   * What the person was told here is different, or may be: whoever shows a count or a list asks
   * for it again. `inbox_changed` says nothing else. A notification about a page that its person
   * cannot open is neither listed nor counted, and no `inbox_changed` says so when a page goes,
   * comes back or is closed to them. A page that comes back, out of the trash or to where they
   * read, is told as a page that changed, and so is a new title, which the inbox shows. So the
   * events about pages ask for it as well.
   */
  const inboxOutdated = () => outdated(keys.inbox(workspace));
  let connected = false;
  return {
    // The connection is new: nothing was heard before it, and what was asked over the old one is
    // not waited for. The first time the page has only just asked who is signed in; after that
    // the role is among what may have been missed.
    ready: () => {
      allElse();
      store.reload(connected ? askSession() : null);
      connected = true;
    },
    // Something was missed on a connection that goes on.
    resync: () => {
      allElse();
      store.changedMuch(askSession());
    },
    pages_changed: ({ page_ids }) => {
      store.changed(page_ids);
      for (const id of page_ids) {
        outdated(keys.page(workspace, id));
        // A tag that a page got or lost is told as a change to the page, and by nothing else.
        outdated(keys.pageTags(workspace, id));
      }
      outdated(keys.tagged(workspace));
      rowsOutdated();
      inboxOutdated();
    },
    pages_removed: ({ page_ids }) => {
      store.removed(page_ids);
      forgetPages(client, workspace, page_ids);
      outdated(keys.tagged(workspace));
      rowsOutdated();
      inboxOutdated();
    },
    tree_changed: () => {
      store.changedMuch();
      rowsOutdated();
      inboxOutdated();
    },
    // What the reader may open has changed, and maybe their role with it. The tree, the spaces
    // and the session are asked for at the same time and put on screen in one step: a space and
    // its pages come and go together, with what the role lets the person do.
    access_changed: () => {
      store.changedMuch(askSession());
      // A guest knows the tags of the pages they can read, so theirs come and go with those pages,
      // and no `tags_changed` says so. The same holds for the properties that those pages have.
      outdated(keys.tags(workspace));
      outdated(keys.properties(workspace));
      inboxOutdated();
    },
    spaces_changed: () => {
      store.spacesChanged();
    },
    members_changed: () => {
      outdated(keys.members(workspace));
      outdated(keys.groups(workspace));
    },
    // The name and the address of a workspace come with the session. Its assistant is told by this
    // event and by no other: an admin of the workspace switched it, or an admin of the server took
    // away what it used, or sends its text elsewhere, and then everybody is asked again.
    workspace_changed: () => {
      outdated(keys.session);
      outdated(keys.workspace(workspace), true);
      outdated(keys.assistant(workspace));
    },
    favorites_changed: () => {
      outdated(keys.favorites(workspace));
      askFavorites();
    },
    inbox_changed: inboxOutdated,
    tags_changed: () => {
      outdated(keys.tags(workspace));
    },
    // What these pages have of their properties is another thing now. A row may stand in another
    // place of its database with that, so the rows of the databases are asked for again as well.
    values_changed: ({ page_ids }) => {
      for (const id of page_ids) outdated(keys.pageProperties(workspace, id));
      rowsOutdated();
    },
    // A property, an option, a column or a view is another one: what is called so, what pages have
    // of it, and the databases that show it. If the event cannot say which, that is everything.
    properties_changed: ({ database_ids }) => {
      outdated(keys.properties(workspace), database_ids !== null);
      if (database_ids === null) return;
      outdated(keys.valued(workspace));
      for (const id of database_ids) outdated(keys.database(workspace, id));
    },
    closed: (why) => {
      // Who is signed in is asked again, and the owner is told at once: it opens the sign-in
      // dialog without waiting for that answer. The socket goes on after the sign-in.
      if (why === "signed_out") outdated(keys.session);
      onEnd(why);
    },
  };
}

/**
 * The same handlers, and after each of them `heard`: for the other screens of the workspace,
 * which listen to this connection instead of opening one of their own. Every event by name, so
 * that a new one stops the build here until it is passed on too.
 */
function alsoTelling(own: EventHandlers, heard: (event: WorkspaceEvent) => void): EventHandlers {
  const then =
    <Event extends WorkspaceEvent>(first: (event: Event) => void) =>
    (event: Event) => {
      first(event);
      heard(event);
    };
  return {
    ready: then(own.ready),
    resync: then(own.resync),
    pages_changed: then(own.pages_changed),
    pages_removed: then(own.pages_removed),
    tree_changed: then(own.tree_changed),
    access_changed: then(own.access_changed),
    spaces_changed: then(own.spaces_changed),
    members_changed: then(own.members_changed),
    workspace_changed: then(own.workspace_changed),
    favorites_changed: then(own.favorites_changed),
    inbox_changed: then(own.inbox_changed),
    tags_changed: then(own.tags_changed),
    values_changed: then(own.values_changed),
    properties_changed: then(own.properties_changed),
    closed: (why) => own.closed(why),
  };
}

/**
 * Listens to the workspace until the result is called. `heard` gets every event after the tree
 * has done its part: by then everything of the workspace is asked for again on `ready` and
 * `resync`, so a listener has nothing to do for those two.
 */
export function watchWorkspace(
  client: QueryClient,
  workspace: WorkspaceId,
  store: TreeStore,
  onEnd: (why: SocketEnd) => void,
  heard: (event: WorkspaceEvent) => void,
): () => void {
  const own = handlers(client, workspace, store, onEnd);
  const events = openWorkspaceEvents(workspace, alsoTelling(own, heard));
  return () => {
    events.close();
  };
}
