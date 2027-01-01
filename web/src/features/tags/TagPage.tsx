import { Link, useParams } from "@tanstack/react-router";
import { Palette, Tag as TagIcon } from "lucide-react";
import { useRef, useState } from "react";

import { parseId } from "@/api/boundary";
import { errorMessage } from "@/api/errors";
import { joined } from "@/api/list";
import type { PageNode, Tag, TagId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { atLeast, Failures, LoadFailure, SettingsPage, When } from "@/features/settings";
import { PageGlyph, pageRef, RowTitle, useTree } from "@/features/tree";
import { showMore } from "@/lib/more-rows";
import { Button, EmptyState, FormError, Icon, Popover, Skeleton } from "@/ui";

import { TagChip } from "./TagChip";
import { DeleteTag, RenameTag, TagColors } from "./tag-forms";
import { pagesWith, useRecolor, useTag, useTaggedPages } from "./use-tag";

const frame = "@container mx-auto w-full max-w-[62rem] px-gutter pt-6 pb-24 shell:pt-10";

/** In place of a tag that the reader does not know: deleted, or on none of their pages. */
function Missing() {
  const { slug, role } = useWorkspace();
  return (
    <div className={frame}>
      <SettingsPage title="Tag not found">
        <EmptyState
          icon={TagIcon}
          title="This tag is not here"
          description={
            role === "guest"
              ? "It was deleted, or it is on no page that is shared with you."
              : "It was deleted, or the link to it is not right."
          }
          action={
            <Link
              to="/w/$slug"
              params={{ slug }}
              className="text-sm font-medium text-accent-text underline underline-offset-[3px]"
            >
              Back to the workspace
            </Link>
          }
        />
      </SettingsPage>
    </div>
  );
}

function Loading() {
  return (
    <div role="status" aria-label="Loading the tag" aria-busy="true" className={frame}>
      <Skeleton shape="block" className="h-8 w-48" />
      <Skeleton className="mt-4 w-64" />
    </div>
  );
}

const row =
  "-mx-2 flex min-h-row items-center gap-2.5 rounded-sm px-2 py-1.5 text-base hover:bg-hover pointer-coarse:min-h-11";

/** One page with the tag: its title as the tree has it now, which is newer than any list. */
function PageRow({ page }: { page: PageNode }) {
  const { slug } = useWorkspace();
  const tree = useTree();
  const now = (tree.status === "ready" ? tree.tree.byId.get(page.id) : undefined) ?? page;
  return (
    <li>
      <Link to="/w/$slug/p/$pageRef" params={{ slug, pageRef: pageRef(now) }} className={row}>
        <PageGlyph icon={now.icon} kind={now.kind} />
        <RowTitle title={now.title} />
        <span className="hidden shrink-0 text-xs text-ink-muted @md:inline">
          Edited <When at={now.updated_at} form="relative" />
        </span>
      </Link>
    </li>
  );
}

function Pages({ tag }: { tag: Tag }) {
  const list = useRef<HTMLUListElement>(null);
  const pages = useTaggedPages(tag.id);
  const { role } = useWorkspace();
  if (pages.data === undefined) {
    if (pages.error !== null) {
      return (
        <LoadFailure
          what="the pages with this tag"
          error={pages.error}
          onRetry={() => void pages.refetch()}
          retrying={pages.isRefetching}
        />
      );
    }
    return (
      <div role="status" aria-label="Loading the pages" aria-busy="true">
        <Skeleton className="w-3/5" />
        <Skeleton className="mt-4 w-2/5" />
      </div>
    );
  }
  const all = joined(pages.data);
  if (all.length === 0) {
    return (
      <EmptyState
        icon={TagIcon}
        title="No page that you can open has this tag"
        description={
          role === "guest"
            ? "None of the pages that are shared with you has it any more."
            : "Add it to a page under the title of the page: type its name there and press Enter. Pages that you cannot open are not listed here."
        }
      />
    );
  }
  const failed = pages.isFetchNextPageError ? pages.error : null;
  return (
    <>
      <ul ref={list} aria-label={`Pages with the tag ${tag.name}`}>
        {all.map((page) => (
          <PageRow key={page.id} page={page} />
        ))}
      </ul>
      {failed !== null && (
        <FormError className="mt-4">
          The next pages could not be loaded. {errorMessage(failed)}
        </FormError>
      )}
      {pages.hasNextPage && (
        <div className="mt-4 flex items-center gap-3 text-sm text-ink-muted">
          <Button
            onClick={() => void showMore(list.current, () => pages.fetchNextPage())}
            loading={pages.isFetchingNextPage}
          >
            {failed === null ? "Show more" : "Try again"}
          </Button>
          More pages have this tag.
        </div>
      )}
    </>
  );
}

type Asking = "nothing" | "rename" | "delete";

interface ActionsProps {
  tag: Tag;
  onAsk: (asking: Asking) => void;
  onColor: (color: Tag["color"]) => void;
}

/** What the reader may do with a tag: rename and recolour it as a member, delete it as an admin. */
function Actions({ tag, onAsk, onColor }: ActionsProps) {
  const { role } = useWorkspace();
  if (!atLeast(role, "member")) return null;
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button onClick={() => onAsk("rename")}>Rename</Button>
      <Popover
        aria-label={`Colour of the tag ${tag.name}`}
        align="end"
        trigger={<Button iconStart={<Icon icon={Palette} />}>Colour</Button>}
      >
        <TagColors color={tag.color} onChoose={onColor} />
      </Popover>
      {atLeast(role, "admin") && (
        <Button variant="ghost" onClick={() => onAsk("delete")}>
          Delete…
        </Button>
      )}
    </div>
  );
}

function Known({ tag }: { tag: Tag }) {
  const pages = useTaggedPages(tag.id);
  const recolor = useRecolor(tag);
  const [asking, setAsking] = useState<Asking>("nothing");
  const loaded = pages.data?.pages.reduce((sum, part) => sum + part.items.length, 0);
  const close = () => setAsking("nothing");
  return (
    <div className={frame}>
      <SettingsPage
        title={tag.name}
        description={
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <TagChip tag={tag} />
            {loaded !== undefined && loaded > 0 && (
              <span>On {pagesWith(loaded, pages.hasNextPage)} that you can open.</span>
            )}
          </span>
        }
        action={<Actions tag={tag} onAsk={setAsking} onColor={(color) => recolor.mutate(color)} />}
      >
        <Failures of={recolor.failures} />
        <Pages tag={tag} />
      </SettingsPage>
      {asking === "rename" && <RenameTag tag={tag} onClose={close} />}
      {asking === "delete" && (
        <DeleteTag tag={tag} loaded={loaded ?? 0} hasMore={pages.hasNextPage} onClose={close} />
      )}
    </div>
  );
}

function TagOf({ id }: { id: TagId }) {
  const state = useTag(id);
  switch (state.status) {
    case "loading":
      return <Loading />;
    case "missing":
      return <Missing />;
    case "known":
      return <Known tag={state.tag} />;
  }
}

/** `/w/$slug/tags/$tagId`: the pages that have one tag, and what can be done with the tag. */
export function TagPage() {
  const { tagId } = useParams({ strict: false });
  const id = parseId("TagId", tagId);
  if (id === null) return <Missing />;
  return <TagOf key={id} id={id} />;
}
