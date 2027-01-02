import { useQuery } from "@tanstack/react-query";
import { Link, useRouter } from "@tanstack/react-router";
import { Lock, Search, Trash2 } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import type { PageId, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import type { DatabasePlace, DatabasePlaces } from "@/editor";
import { DatabaseView, type InText, isUndoKey, TextHead } from "@/features/databases";
import { atLeastLevel, pageQuery } from "@/features/sharing";
import { PageGlyph, pageRef, useTree } from "@/features/tree";
import { Button, Dialog, Icon, TextField } from "@/ui";

import { databasesIn } from "./directory";
import { shownName } from "./names";
import { Peek } from "./peek";
import { pageView } from "./view";

/** Goes to a page by its id alone: its title is put into the address once it is there. */
function useOpenPage(): (id: PageId) => void {
  const router = useRouter();
  const { slug } = useWorkspace();
  return (id) =>
    void router.navigate({
      to: "/w/$slug/p/$pageRef",
      params: { slug, pageRef: pageRef({ id, title: "" }) },
    });
}

/** One line in the place of rows: nothing more is coming there. */
function Instead({ place, children }: { place: DatabasePlace; children: ReactNode }) {
  const drawn = useEffectEvent(place.drawn);
  useEffect(() => drawn(), []);
  return (
    <p className="flex items-center gap-2 rounded-md bg-sunken px-3 py-2 text-sm text-ink-muted">
      {children}
    </p>
  );
}

/** The database as a link, where its rows cannot stand: on its own page, or for a page that has none. */
function AsLink({ node }: { node: PageNode }) {
  const { slug } = useWorkspace();
  return (
    <Link
      to="/w/$slug/p/$pageRef"
      params={{ slug, pageRef: pageRef(node) }}
      className="flex min-w-0 items-center gap-2 underline underline-offset-[3px]"
    >
      <PageGlyph icon={node.icon} kind={node.kind} />
      <bdi className="truncate">{shownName(node.title)}</bdi>
    </Link>
  );
}

/** Draws a row beside the page. Of several databases in a text, one has that room at a time. */
export interface RowsBeside {
  onBeside: () => void;
  /** Whether something else of the page has taken the room since. */
  isTaken: boolean;
}

interface OneProps {
  place: DatabasePlace;
  /** The page whose text it is in. */
  page: PageId;
  /** Whether the reader may change that page. */
  editable: boolean;
  beside: RowsBeside | null;
}

/** What there is to know of the page that a place is for. */
function useDatabaseAt(id: PageId | null, page: PageId) {
  const workspace = useWorkspace();
  const tree = useTree();
  const node = tree.status === "ready" && id !== null ? tree.tree.byId.get(id) : undefined;
  // The tree has every database that the reader can open, but for one that is a row, or that has gone to the trash.
  const isUnknown = tree.status !== "loading" && node === undefined && id !== null;
  const asked = useQuery({
    ...pageQuery(workspace.id, id ?? page),
    enabled: isUnknown,
    meta: { handles: "all" },
  });
  const known = isUnknown ? asked : { data: undefined, error: null };
  return { view: pageView({ id, node, asked: known }), again: () => void asked.refetch() };
}

/** One database in the text, as whoever reads the page may see it. */
function One(props: OneProps) {
  const { place, page } = props;
  const { view, again } = useDatabaseAt(place.page, page);
  useLeftKeys(place);
  switch (view.status) {
    case "loading":
      return null;
    case "missing":
      return (
        <Instead place={place}>
          <Icon icon={Lock} size="sm" />
          There is a database here that you cannot open, or that was deleted.
        </Instead>
      );
    case "failed":
      return (
        <Instead place={place}>
          This database could not be loaded.
          <Button size="sm" onClick={again}>
            Try again
          </Button>
        </Instead>
      );
    case "open":
      if (view.state.state === "trashed") {
        return (
          <Instead place={place}>
            <Icon icon={Trash2} size="sm" />
            <span>
              The database <bdi>“{shownName(view.node.title)}”</bdi> is in the trash.
            </span>
          </Instead>
        );
      }
      return view.node.kind === "database" && view.node.id !== page ? (
        <Rows {...props} node={view.node} />
      ) : (
        <Instead place={place}>
          <AsLink node={view.node} />
        </Instead>
      );
  }
}

/** The rows, as their own page shows them, as far as there is room. */
function Rows({ node, place, page, editable, beside }: OneProps & { node: PageNode }) {
  const open = useOpenPage();
  const inText: InText = {
    key: `${page}:${place.block ?? place.key}`,
    view: place.view,
    onViewForAll: editable ? place.showView : null,
    onAll: () => open(node.id),
    onDrawn: place.drawn,
  };
  const mayChange = atLeastLevel(node.level, "edit");
  const room = beside && {
    onBeside: beside.onBeside,
    peek: (row: PageId, onClose: () => void, menu: ReactNode) =>
      beside.isTaken ? null : <Peek id={row} onClose={onClose} menu={menu} />,
  };
  return (
    <DatabaseView
      node={node}
      editable={mayChange}
      onWhole={open}
      beside={room}
      inText={inText}
      head={(now) => <TextHead node={node} editable={mayChange} view={now} inText={inText} />}
    />
  );
}

/** Hears the keys that nothing in the rows has answered: the element is the one that they are drawn in, so this comes last. */
function useLeftKeys({ element, leave }: DatabasePlace): void {
  const onKey = useEffectEvent((event: globalThis.KeyboardEvent) => {
    // The text takes back no step for a key that is pressed here.
    if (isUndoKey(event)) event.preventDefault();
    if (event.key !== "Escape" || event.defaultPrevented) return;
    event.preventDefault();
    leave();
  });
  useEffect(() => {
    const hear = (event: globalThis.KeyboardEvent) => onKey(event);
    element.addEventListener("keydown", hear);
    return () => element.removeEventListener("keydown", hear);
  }, [element]);
}

interface ChooseProps {
  onChosen: (database: PageId | null) => void;
}

/** The databases that the person can open, to show one of them in the text. */
function Choose({ onChosen }: ChooseProps) {
  const tree = useTree();
  const [words, setWords] = useState("");
  const field = useRef<HTMLInputElement>(null);
  const found = tree.status === "ready" ? databasesIn(tree.tree, words) : [];
  return (
    <Dialog
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) onChosen(null);
      }}
      title="Show a database here"
      description="It stays the page that it is. Whoever cannot open it sees nothing of it here."
      initialFocus={field}
    >
      <TextField
        ref={field}
        label="Find a database"
        iconStart={<Icon icon={Search} />}
        value={words}
        onChange={(event) => setWords(event.target.value)}
      />
      <ul aria-label="Databases" className="mt-3 max-h-72 overflow-y-auto">
        {found.map(({ node, place }) => (
          <li key={node.id}>
            <button
              type="button"
              onClick={() => onChosen(node.id)}
              className="flex min-h-control w-full items-center gap-2 rounded-sm px-2 py-1 text-start hover:bg-hover"
            >
              <PageGlyph icon={node.icon} kind={node.kind} />
              <bdi className="truncate">{shownName(node.title)}</bdi>
              <span className="ml-auto truncate text-xs text-ink-muted">{place}</span>
            </button>
          </li>
        ))}
      </ul>
      {found.length === 0 && (
        <p role="status" className="py-3 text-sm text-ink-muted">
          {words.trim() === ""
            ? "There is no database that you can open yet."
            : "No database is called that."}
        </p>
      )}
    </Dialog>
  );
}

export interface TextDatabasesProps {
  places: DatabasePlaces;
  page: PageId;
  editable: boolean;
  beside: RowsBeside | null;
}

/**
 * The databases in the text of a page. The text has an element for each of them, and what is in it is drawn from here, where
 * the session, the tree and the panel beside the page are.
 */
export function TextDatabases({ places, page, editable, beside }: TextDatabasesProps) {
  const list = useSyncExternalStore(places.list.subscribe, places.list.get);
  const choosing = useSyncExternalStore(places.choosing.subscribe, places.choosing.get);
  // The one whose row is beside the page.
  const [holder, setHolder] = useState<number | null>(null);
  return (
    <>
      {list.map((place) =>
        createPortal(
          <One
            place={place}
            page={page}
            editable={editable}
            beside={
              beside && {
                onBeside: () => {
                  setHolder(place.key);
                  beside.onBeside();
                },
                isTaken: beside.isTaken || holder !== place.key,
              }
            }
          />,
          place.element,
          String(place.key),
        ),
      )}
      {choosing !== null && <Choose onChosen={choosing} />}
    </>
  );
}
