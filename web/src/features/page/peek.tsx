import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Maximize2, X } from "lucide-react";
import { useEffect, useEffectEvent, useRef, type ReactNode } from "react";

import type { PageId, PageNode } from "@/api/types";
import { PanelSlot } from "@/app/panel-slot";
import { useMe, useWorkspace } from "@/app/session";
import { PageBody } from "@/editor";
import type { OpenRow } from "@/features/databases";
import { PageProperties } from "@/features/properties";
import { atLeastLevel, pageQuery } from "@/features/sharing";
import { PageTags } from "@/features/tags";
import { useTextHelp } from "@/features/text-help";
import { pageRef, useInTree, useTree } from "@/features/tree";
import { headingLook } from "@/lib/page-heading";
import { Icon, IconButton, Skeleton } from "@/ui";

import { focusShown } from "@/lib/focus";
import { usePageDirectory } from "./directory";
import { usePageLinks } from "./links";
import { shownName } from "./names";
import { TextDatabases } from "./text-databases";
import { TitleField } from "./title-field";
import { pageView } from "./view";

function Row({ node }: { node: PageNode }) {
  const workspace = useWorkspace();
  const editable = atLeastLevel(node.level, "edit");
  const pages = usePageDirectory(node.id);
  const links = usePageLinks(node.id);
  const help = useTextHelp(node.id);
  const me = useMe();
  const page = useQuery(pageQuery(workspace.id, node.id)).data;
  const by = page?.created_by?.user_id;
  return (
    <article>
      {editable ? (
        <TitleField page={node.id} title={node.title} stands="beside" />
      ) : (
        <h2 className={headingLook("screen")}>
          <bdi className="wrap-anywhere">{shownName(node.title)}</bdi>
        </h2>
      )}
      <PageTags page={node.id} editable={editable} label="Tags of the row" />
      <PageProperties node={node} editable={editable} label="Properties of the row" />
      <PageBody
        workspace={workspace.id}
        page={node.id}
        level={node.level}
        pages={pages}
        links={links}
        comments={null}
        help={help}
        // There is no room for a row beside a row: each is opened whole.
        databases={(places) => (
          <TextDatabases places={places} page={node.id} editable={editable} beside={null} />
        )}
        mention={null}
        maker={page === undefined ? null : by === me.user_id ? "me" : "another"}
      />
    </article>
  );
}

function Shown({ id }: { id: PageId }) {
  const workspace = useWorkspace();
  const tree = useTree();
  useInTree(id);
  const asked = useQuery(pageQuery(workspace.id, id));
  const node = tree.status === "ready" ? tree.tree.byId.get(id) : undefined;
  const view = pageView({ id, node, asked });
  switch (view.status) {
    case "loading":
      return (
        <div role="status" aria-label="Loading the row" aria-busy="true" className="grid gap-4">
          <Skeleton shape="block" className="h-8 w-3/5" />
          <Skeleton className="w-4/5" />
        </div>
      );
    case "missing":
      return <p className="text-sm text-ink-muted">This row is no longer there.</p>;
    case "failed":
      return <p className="text-sm text-ink-muted">This row could not be loaded.</p>;
    case "open":
      return view.state.state === "trashed" ? (
        <p className="text-sm text-ink-muted">This row is in the trash.</p>
      ) : (
        <Row node={view.node} />
      );
  }
}

export interface PeekProps {
  row: OpenRow;
  onClose: () => void;
  /** What can be done with the row, as in its database. */
  menu: ReactNode;
}

/**
 * A row beside its database: its name, its properties and its text, all of them to be changed as on its own page, which one
 * press leads to. The keyboard goes into it when it opens, and back to the row when it is closed.
 */
export function Peek({ row: { id, turn }, onClose, menu }: PeekProps) {
  const { slug } = useWorkspace();
  const tree = useTree();
  const node = tree.status === "ready" ? tree.tree.byId.get(id) : undefined;
  const box = useRef<HTMLDivElement>(null);
  return (
    <PanelSlot label="Row" width="wide" asked={turn}>
      <Arrival key={`${id} ${turn}`} box={box} />
      <Escape box={box} onClose={onClose} />
      <div ref={box} tabIndex={-1} className="flex min-h-0 flex-1 flex-col outline-none">
        <div className="flex h-control-lg shrink-0 items-center gap-1 px-3">
          <Link
            to="/w/$slug/p/$pageRef"
            params={{ slug, pageRef: pageRef(node ?? { id, title: "" }) }}
            className="flex h-control items-center gap-2 rounded-sm px-2 text-sm text-ink-muted hover:bg-hover hover:text-ink"
          >
            <Icon icon={Maximize2} />
            Open as page
          </Link>
          <span className="ml-auto">{menu}</span>
          <IconButton icon={X} label="Close the row" onClick={onClose} />
        </div>
        <div key={id} className="min-h-0 flex-1 overflow-y-auto px-6 pt-3 pb-16">
          <Shown id={id} />
        </div>
      </div>
    </PanelSlot>
  );
}

/** Puts the keyboard into the panel when a row is opened, once the panel is there to take it. */
function Arrival({ box }: { box: { current: HTMLElement | null } }) {
  useEffect(() => {
    // A row without a name is there to be named.
    const title = box.current?.querySelector("textarea");
    focusShown(title?.value === "" ? title : box.current);
  }, [box]);
  return null;
}

/** Closes the panel with Escape, unless something in it takes that key: it hears of it first. */
function Escape({ box, onClose }: { box: { current: HTMLElement | null }; onClose: () => void }) {
  const close = useEffectEvent(onClose);
  useEffect(() => {
    const hear = (event: globalThis.KeyboardEvent) => {
      const isHere = event.target instanceof Node && box.current?.contains(event.target) === true;
      if (event.key === "Escape" && !event.defaultPrevented && isHere) close();
    };
    document.addEventListener("keydown", hear);
    return () => document.removeEventListener("keydown", hear);
  }, [box]);
  return null;
}
