import { Link } from "@tanstack/react-router";
import { FileText, Plus, Table2 } from "lucide-react";

import type { PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { pageRef, useTree, useTreeActions } from "@/features/tree";
import { Icon } from "@/ui";

import { UNTITLED } from "./names";

const row =
  "-mx-1.5 flex min-h-row items-center gap-2 rounded-sm px-1.5 py-1 text-left text-base hover:bg-hover";

function Glyph({ icon, kind }: Pick<PageNode, "icon" | "kind">) {
  if (icon === null) {
    return <Icon icon={kind === "database" ? Table2 : FileText} className="text-ink-faint" />;
  }
  return (
    <span aria-hidden="true" className="grid size-4 shrink-0 place-items-center leading-none">
      {icon}
    </span>
  );
}

function Title({ title }: Pick<PageNode, "title">) {
  return (
    <span dir="auto" className={`min-w-0 flex-1 truncate ${title === "" ? "text-ink-faint" : ""}`}>
      {title === "" ? UNTITLED : title}
    </span>
  );
}

export interface SubpagesProps {
  node: PageNode;
  /** Whether the reader may put pages into this one. */
  editable: boolean;
}

/**
 * The pages inside a page, as a list, with the way to add one. It stands where the text of the
 * page will be. A page that is still being made is listed, and leads nowhere yet.
 */
export function Subpages({ node, editable }: SubpagesProps) {
  const { slug } = useWorkspace();
  const tree = useTree();
  const { create } = useTreeActions();
  const inside = { in: "page", page_id: node.id } as const;
  const pages = tree.status === "ready" ? tree.tree.childrenOf(inside) : [];
  if (pages.length === 0 && !editable) return null;
  return (
    <section className="mt-8 border-t border-line pt-5">
      {pages.length > 0 && (
        <>
          <h2 className="mb-1.5 text-xs font-semibold text-ink-faint">Pages inside</h2>
          <ul>
            {pages.map((page) => (
              <li key={page.id}>
                {/* The server gives every page its sort key: without one it is not made yet. */}
                {page.sort_key === null ? (
                  <span aria-busy="true" className={`${row} opacity-60`}>
                    <Glyph icon={page.icon} kind={page.kind} />
                    <Title title={page.title} />
                  </span>
                ) : (
                  <Link
                    to="/w/$slug/p/$pageRef"
                    params={{ slug, pageRef: pageRef(page) }}
                    className={row}
                  >
                    <Glyph icon={page.icon} kind={page.kind} />
                    <Title title={page.title} />
                  </Link>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
      {editable && (
        <button
          type="button"
          onClick={() => create.mutate({ parent: inside, order: { to: "last" } })}
          className={`${row} w-[calc(100%+0.75rem)] text-ink-muted hover:text-ink`}
        >
          <Icon icon={Plus} />
          New page inside
        </button>
      )}
    </section>
  );
}
