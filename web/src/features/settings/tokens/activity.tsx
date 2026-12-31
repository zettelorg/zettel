import { Link } from "@tanstack/react-router";
import { Activity } from "lucide-react";
import { useState } from "react";

import type { ApiTokenId, PageId, PageNode, PageWas, ParentRef, TokenActivity } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { called, pageRef, useTreeActions } from "@/features/tree";
import { Badge, Button, cx, Select } from "@/ui";

import { viaWords } from "../shared/audit-sentences";
import type { Column } from "../shared/data-table";
import { Section, textLink } from "../shared/frame";
import { ListSection } from "../shared/list";
import { onSingleClick } from "../shared/once";
import { LoadMore } from "../shared/paged";
import { When } from "../shared/time";
import type { Around } from "./activity-around";
import { renamedOf } from "./activity-renames";
import { movedOf, undoHint } from "./activity-undo";
import { becameOf, deedWords, outcomeWords, triedWords } from "./activity-words";
import { deedOf, PAGE } from "./operations";
import { usePageNames, type Named } from "./page-names";
import { Reads } from "./reads";
import { useTokenActivity } from "./use-activity";
import { knownSpaces, useSpaceChoices } from "./use-spaces";

/** A page as a line names it: by its title with a link, as long as the person can open it. */
function PageName({ named }: { named: Named }) {
  const { slug } = useWorkspace();
  switch (named.known) {
    // What is known about a page without a name is said below the sentence.
    case "not_yet":
    case "unnamed":
    case "no":
      return "a page";
    case "yes":
      return (
        <>
          the page{" "}
          <Link
            to="/w/$slug/p/$pageRef"
            params={{ slug, pageRef: pageRef(named.node) }}
            className={textLink}
          >
            {called(named.node)}
          </Link>
        </>
      );
  }
}

interface MoveBackProps {
  page: PageId;
  title: string;
  to: ParentRef;
}

/** Puts a page that a program moved back where it was, as the last one there. */
function MoveBack({ page, title, to }: MoveBackProps) {
  const { move } = useTreeActions();
  return (
    <Button
      size="sm"
      className="mt-1.5 self-start"
      // Its row may have moved under the pointer, with a newer line above it.
      onClick={onSingleClick(() => move.mutate({ page, parent: to, order: { to: "last" } }))}
    >
      Move back <span className="sr-only">{title}</span>
    </Button>
  );
}

/** Gives a page back what a program took from its title, its icon or its other names, where nobody has changed it since. */
function PutBack({ page, was }: { page: PageNode; was: PageWas }) {
  const { putBack } = useTreeActions();
  return (
    <Button
      size="sm"
      className="mt-1.5 self-start"
      onClick={onSingleClick(() => putBack.mutate({ page: page.id, was }))}
    >
      Put back <span className="sr-only">what {called(page)} was called</span>
    </Button>
  );
}

const note = "text-xs text-ink-muted";

/** One change, as a sentence, with what became of it and how it can be put back. */
function Line({ entry, around }: { entry: TokenActivity; around: Around }) {
  const deed = deedOf(entry);
  const [before, after] = deedWords[becameOf(entry.outcome)](deed).split(PAGE);
  const outcome = outcomeWords(entry.outcome);
  const undo = undoHint(entry, around);
  const named = around.nameOf(entry.subject);
  // Said of whatever a program did with it, except putting it there, which says so itself.
  const inTrash = named.known === "yes" && named.trashed && deed.undo !== "restore_it";
  const about = after !== undefined && named.known === "no";
  const moved = movedOf(entry, around);
  const renamed = renamedOf(entry, around);
  const tried = triedWords(entry);
  return (
    <span className="flex min-w-0 flex-col gap-0.5 py-0.5 whitespace-normal">
      <span className="break-words text-ink">
        <span className="font-medium">{entry.token_name}</span> {before}
        {after !== undefined && <PageName named={named} />}
        {after}, {viaWords[entry.via]}.
      </span>
      {outcome !== null && (
        <span className="flex flex-wrap items-baseline gap-x-2 text-xs text-ink-muted">
          <Badge tone="warn">{outcome.badge}</Badge>
          {outcome.text}
        </span>
      )}
      {tried !== null && <span className={note}>{tried}</span>}
      {inTrash && <span className={note}>This page is in the trash now.</span>}
      {about && <span className={note}>This page is gone, or you can no longer open it.</span>}
      {undo !== null && <span className={note}>{undo}</span>}
      {/* Where the list has one column, the line says when as well. */}
      <span className={cx(note, "@2xl:hidden")}>
        <When at={entry.at} form="moment" />
      </span>
      {moved.was === "known" && moved.way.is === "open" && (
        <MoveBack page={moved.way.page.id} title={called(moved.way.page)} to={moved.from} />
      )}
      {renamed.was === "known" && renamed.way.is === "open" && (
        <PutBack page={renamed.way.page} was={renamed.way.undo} />
      )}
    </span>
  );
}

const ALL = "all";
type Shown = ApiTokenId | typeof ALL;

/** The tokens that the lines name, each once, by the name it had last. */
function tokensIn(entries: readonly TokenActivity[]) {
  const names = new Map<ApiTokenId, string>();
  for (const { token_id, token_name } of entries) {
    if (!names.has(token_id)) names.set(token_id, token_name);
  }
  return [...names].map(([value, label]) => ({ value, label }));
}

/**
 * What programs changed with the viewer's tokens, or tried to: a sentence each, newest first,
 * with how to put it back as far as that goes, and above it how much each token read per day.
 */
export function ActivitySection() {
  const activity = useTokenActivity();
  const [shown, setShown] = useState<Shown>(ALL);
  const entries = activity.data ?? [];
  // The subject of a line is a page only when the operation is about one.
  const nameOf = usePageNames(
    entries.map((entry) => ({
      subject: deedOf(entry).did.includes(PAGE) ? entry.subject : null,
      moved_from: entry.moved_from,
    })),
  );
  // The names of the spaces, for where a page was. Who reads each is not asked for here.
  const around: Around = { nameOf, spaces: knownSpaces(useSpaceChoices(false)) };
  const tokens = tokensIn(entries);
  const listed = shown === ALL ? entries : entries.filter((entry) => entry.token_id === shown);

  const columns: Column<TokenActivity>[] = [
    {
      id: "what",
      header: "What it did",
      cell: (entry) => <Line entry={entry} around={around} />,
    },
    {
      id: "when",
      header: "When",
      show: "wide",
      cell: (entry) => <When at={entry.at} form="moment" />,
    },
  ];

  return (
    <Section
      title="What your tokens did"
      description="Every change that a program made with one of your tokens, or tried to make, in the last 90 days. Only you can see this. To stop a program at once, revoke its token."
    >
      <Reads />
      {tokens.length > 1 && (
        <Select<Shown>
          label="Show"
          className="mb-4 max-w-xs"
          value={shown}
          onValueChange={setShown}
          options={[{ value: ALL, label: "All tokens" }, ...tokens]}
        />
      )}
      <ListSection
        query={{ ...activity, data: activity.data === undefined ? undefined : listed }}
        what="what your tokens did"
        caption="What your tokens did"
        columns={columns}
        rowKey={(entry) => entry.id}
        empty={{
          icon: Activity,
          title: "Nothing yet",
          description:
            "When a program changes something with one of your tokens, or tries to and is refused, it is listed here.",
        }}
      />
      <LoadMore of={activity} />
    </Section>
  );
}
