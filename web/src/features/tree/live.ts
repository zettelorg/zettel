import type { QueryClient } from "@tanstack/react-query";

import type { WorkspaceEvent, WorkspaceId } from "@/api/types";

import type { MoveQuestion } from "./actions";
import { askPersonal, forgetPages, watchWorkspace, type SocketEnd } from "./events";
import { treeSource } from "./load";
import { savedTree, spacesQuery } from "./queries";
import { Slot } from "./slot";
import { TreeStore } from "./store";

/** The tree of one workspace, and the way to keep it current. */
export interface Live {
  workspace: WorkspaceId;
  store: TreeStore;
  /**
   * The moves that wait for the person to agree, because they change who can open the page or
   * put it where a public link shows it, in the order they are asked. Each is asked by itself.
   */
  asking: Slot<readonly MoveQuestion[]>;
  /**
   * Opens the socket and keeps the tree current until the result is called. `onEnd` says that
   * the workspace is over for the person, or their session.
   */
  connect: (onEnd: (why: SocketEnd) => void) => () => void;
  /**
   * Tells `on` about every event of the workspace until the result is called. There is one
   * connection for a workspace in a tab, this one: whoever else needs its events listens here.
   */
  listen: (on: (event: WorkspaceEvent) => void) => () => void;
}

/** How long the tree may be newer than its saved copy. */
const SAVE_AFTER = 1000;
const LONGEST_WAIT = 30_000;

/** 1, 2, 4, 8, 16, 30 s, each times a random 0.5 to 1.5: the same patience as the socket has. */
const waitAfter = (failures: number) =>
  Math.min(1000 * 2 ** (failures - 1), LONGEST_WAIT) * (0.5 + Math.random());

/**
 * The tree of `workspace`, not yet connected: making it asks nothing of anybody, so a component
 * can make it while it renders.
 */
export function createLive(client: QueryClient, workspace: WorkspaceId): Live {
  const saved = savedTree(workspace);
  const spaces = spacesQuery(workspace);
  const timers = new Set<ReturnType<typeof setTimeout>>();
  let saving: ReturnType<typeof setTimeout> | undefined;
  let asking: ReturnType<typeof setTimeout> | undefined;
  let connected = false;
  const listeners = new Set<(event: WorkspaceEvent) => void>();
  const heard = (event: WorkspaceEvent) => {
    for (const on of [...listeners]) on(event);
  };

  const later = (run: () => void, wait: number) => {
    const timer = setTimeout(() => {
      timers.delete(timer);
      if (connected) run();
    }, wait);
    timers.add(timer);
    return timer;
  };

  const store = new TreeStore(
    treeSource(workspace),
    {
      gone: (ids) => forgetPages(client, workspace, ids),
      // A page that is back, from the trash or by a share, may be a favourite or a recent page
      // again, and nothing else says so. Pages come in bursts, so the lists are asked for once.
      appeared: () => {
        asking ??= later(() => {
          asking = undefined;
          askPersonal(client, workspace);
        }, SAVE_AFTER);
      },
      // For every other screen that shows the spaces: they are in the cache as they are on screen.
      spaces: (list) => client.setQueryData(spaces.queryKey, [...list]),
      // Copying the tree costs time with its size, so a burst of changes is saved once.
      saved: () => {
        saving ??= later(() => {
          saving = undefined;
          client.setQueryData(saved.queryKey, store.snapshot());
        }, SAVE_AFTER);
      },
    },
    (again, failures) => later(again, waitAfter(failures)),
  );

  /** A tree that was saved in this browser is shown until the server's is there. */
  const seed = () => {
    store.seed(client.getQueryData(saved.queryKey), client.getQueryData(spaces.queryKey));
  };

  const connect: Live["connect"] = (onEnd) => {
    connected = true;
    client.setQueryDefaults(saved.queryKey, { staleTime: Infinity, gcTime: Infinity });
    seed();
    // A saved cache is read back from disk after the page has started.
    const stopSeeding = client.getQueryCache().subscribe(({ type }) => {
      if (type === "added" || type === "updated") seed();
    });
    const stopWatching = watchWorkspace(client, workspace, store, onEnd, heard);
    return () => {
      connected = false;
      stopWatching();
      stopSeeding();
      store.halt();
      for (const timer of timers) clearTimeout(timer);
      timers.clear();
      saving = undefined;
      asking = undefined;
    };
  };

  const listen: Live["listen"] = (on) => {
    listeners.add(on);
    return () => {
      listeners.delete(on);
    };
  };

  return { workspace, store, asking: new Slot<readonly MoveQuestion[]>([]), connect, listen };
}
