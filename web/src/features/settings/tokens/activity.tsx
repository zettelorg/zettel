import { Link } from "@tanstack/react-router";
import { Activity } from "lucide-react";
import { useState } from "react";

import type { ApiTokenId, PageId, PageNode, ParentRef, TokenActivity } from "@/api/types";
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
import { becameOf, deedWords, outcomeWords, undoWords } from "./activity-words";
import { deedOf, PAGE } from "./operations";
import { usePageNames, type Named } from "./page-names";
import { Reads } from "./reads";
import { useTokenActivity } from "./use-activity";
import { useSpaceChoices, type SpaceChoice } from "./use-spaces";

type NameOf = (id: string | null) => Named;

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

/** What a page was in before a program moved it, for "It was in … before." */
function placeName(from: ParentRef, nameOf: NameOf, spaces: readonly SpaceChoice[]): string {
  if (from.in === "space") {
    const space = spaces.find((one) => one.space.id === from.space_id);
    return space === undefined ? "a space you cannot open" : `the space ${space.name}`;
  }
  const page = nameOf(from.page_id);
  return page.known === "yes" ? called(page.node) : "another page";
}

const samePlace = (a: ParentRef, b: ParentRef | null) =>
  b !== null &&
  ((a.in === "space" && b.in === "space" && a.space_id === b.space_id) ||
    (a.in === "page" && b.in === "page" && a.page_id === b.page_id));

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

/** What is known about a move that a program made, for putting the page back. */
type Moved =
  /** The line is no move, or the move was not made. */
  | { was: "no_move" }
  /** The old place is gone, or the person cannot see it. */
  | { was: "somewhere_unknown" }
  /** `page` is the page to move back, or `null` when it is there already, or out of reach. */
  | { was: "known"; from: ParentRef; back: boolean; page: PageNode | null };

function movedOf(entry: TokenActivity, named: Named): Moved {
  const made = entry.outcome.kind === "done";
  if (deedOf(entry.operation).undo !== "move_back" || !made) return { was: "no_move" };
  const from = entry.moved_from;
  if (from === null) return { was: "somewhere_unknown" };
  if (named.known !== "yes") return { was: "known", from, back: false, page: null };
  const back = samePlace(from, named.place);
  return { was: "known", from, back, page: back || named.trashed ? null : named.node };
}

interface LineProps {
  entry: TokenActivity;
  nameOf: NameOf;
  spaces: readonly SpaceChoice[];
}

/** How a change can be put back, as far as that goes, or `null` when nothing is known of it. */
function undoHint({ entry, nameOf, spaces }: LineProps): string | null {
  const { undo } = deedOf(entry.operation);
  if (entry.outcome.kind !== "done" || undo === null) return null;
  const moved = movedOf(entry, nameOf(entry.subject));
  switch (moved.was) {
    case "no_move":
      return undoWords[undo];
    case "somewhere_unknown":
      return "Where it was before is gone, or you can no longer see it.";
    case "known": {
      const before = `It was in ${placeName(moved.from, nameOf, spaces)} before`;
      if (moved.back) return `${before}, and is back there now.`;
      return moved.page === null ? `${before}.` : `${before}. ${undoWords[undo]}`;
    }
  }
}

const note = "text-xs text-ink-muted";

/** One change, as a sentence, with what became of it and how it can be put back. */
function Line(props: LineProps) {
  const { entry, nameOf } = props;
  const deed = deedOf(entry.operation);
  const [before, after] = deedWords[becameOf(entry.outcome)](deed).split(PAGE);
  const outcome = outcomeWords(entry.outcome);
  const undo = undoHint(props);
  const named = nameOf(entry.subject);
  // Said of whatever a program did with it, except putting it there, which says so itself.
  const inTrash = named.known === "yes" && named.trashed && deed.undo !== "restore_it";
  const about = after !== undefined && named.known === "no";
  const moved = movedOf(entry, named);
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
      {inTrash && <span className={note}>This page is in the trash now.</span>}
      {about && <span className={note}>This page is gone, or you can no longer open it.</span>}
      {undo !== null && <span className={note}>{undo}</span>}
      {/* Where the list has one column, the line says when as well. */}
      <span className={cx(note, "@2xl:hidden")}>
        <When at={entry.at} form="moment" />
      </span>
      {moved.was === "known" && moved.page !== null && (
        <MoveBack page={moved.page.id} title={called(moved.page)} to={moved.from} />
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
    entries.map(({ operation, subject, moved_from }) => ({
      subject: deedOf(operation).did.includes(PAGE) ? subject : null,
      moved_from,
    })),
  );
  // The names of the spaces, for where a page was. Who reads each is not asked for here.
  const spaces = useSpaceChoices(false);
  const tokens = tokensIn(entries);
  const listed = shown === ALL ? entries : entries.filter((entry) => entry.token_id === shown);

  const columns: Column<TokenActivity>[] = [
    {
      id: "what",
      header: "What it did",
      cell: (entry) => <Line entry={entry} nameOf={nameOf} spaces={spaces} />,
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
            "When a program changes something with one of your tokens, or is refused, it is listed here.",
        }}
      />
      <LoadMore of={activity} />
    </Section>
  );
}
