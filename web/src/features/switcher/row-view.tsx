import {
  CalendarDays,
  ChevronsDown,
  CornerDownRight,
  House,
  LayoutGrid,
  LogOut,
  MailPlus,
  Moon,
  Plus,
  SlidersHorizontal,
  Sun,
  Tag,
  Trash2,
  UserRound,
  type LucideIcon,
} from "lucide-react";

import type { TextPart } from "@/api/types";
import { shortPath } from "@/features/home";
import { PageGlyph, UNTITLED } from "@/features/tree";
import { fromNow } from "@/lib/from-now";
import { cx, Icon } from "@/ui";

import { actionIds, isOffer, type Action, type ActionId } from "./actions";
import { HitRow } from "./hit-row";
import { fromFirstMark, marked, type Piece } from "./marks";
import type { ChoiceRow, PageRow, Row } from "./rows";
import { TextParts } from "./text-parts";

/** What stands before each of the things a filter can become. */
export const filterIcons = {
  pick_in: CornerDownRight,
  pick_space: LayoutGrid,
  pick_tag: Tag,
  pick_by: UserRound,
  pick_edited: CalendarDays,
  pick_created: CalendarDays,
} as const satisfies Record<ChoiceRow["group"], LucideIcon>;

const actionIcons = {
  new_page_here: Plus,
  new_space: LayoutGrid,
  new_page: Plus,
  home: House,
  settings: SlidersHorizontal,
  invite: MailPlus,
  trash: Trash2,
  account: UserRound,
  theme: Moon,
  sign_out: LogOut,
} as const satisfies Record<ActionId, LucideIcon>;

/** The theme's row shows where it leads: the sun while it is dark. */
function iconOf({ id, label }: Action): LucideIcon {
  if (isOffer(id)) return Plus;
  if (id === "theme" && label.startsWith("Light")) return Sun;
  return actionIcons[actionIds.find((fixed) => fixed === id) ?? "home"];
}

/** The pieces of a title as the one place that marks matches takes them. */
const asParts = (pieces: readonly Piece[]): TextPart[] =>
  pieces.map(({ text, mark }) => ({ text, emphasis: mark ? "matched" : "plain" }));

/**
 * A title with what was found in it marked, cut off at its end whichever way its script runs. A
 * long one whose match the row would cut off is shown from a little before the match on: what was
 * found is what the person looks for. A screen reader gets the title whole.
 */
function Title({
  title,
  marks,
  also,
}: Pick<PageRow["page"], "title"> & Pick<PageRow, "marks" | "also">) {
  const part = fromFirstMark(title, marks);
  const pieces = <TextParts parts={asParts(marked(part.title, part.marks))} />;
  return (
    <span
      dir="auto"
      className={cx("min-w-0 truncate text-left font-medium", title === "" && "text-ink-faint")}
    >
      {title === "" && UNTITLED}
      {part.cut && <span className="sr-only">{title}</span>}
      {part.cut ? <span aria-hidden="true">…{pieces}</span> : pieces}
      {also !== null && (
        <span className="font-normal text-ink-muted">
          {" "}
          also <TextParts parts={asParts(marked(also.name, also.marks))} />
        </span>
      )}
    </span>
  );
}

/**
 * Where the page is, and for one the person opened, when. Beside the title where there is room,
 * and under it on a narrow screen.
 */
function Place({ row, now }: { row: PageRow; now: string }) {
  return (
    <span className="col-start-2 row-start-2 flex min-w-0 items-baseline gap-1.5 text-xs text-ink-muted shell:col-start-3 shell:row-start-1 shell:max-w-64">
      <span dir="auto" className="min-w-0 truncate">
        {shortPath(row.path)}
      </span>
      {row.visited !== null && (
        <time dateTime={row.visited} className="shrink-0 text-ink-faint">
          {fromNow(row.visited, now)}
        </time>
      )}
    </span>
  );
}

/** What stands in a row of the switcher. `now` is the time its distances are counted from. */
export function RowView({ row, now }: { row: Row; now: string }) {
  switch (row.kind) {
    case "page":
      // What the server says of it has a line of its text as well.
      if (row.hit !== undefined && row.group === "pages") return <HitRow hit={row.hit} />;
      return (
        <>
          <PageGlyph icon={row.page.icon} />
          <Title title={row.page.title} marks={row.marks} also={row.also} />
          <Place row={row} now={now} />
        </>
      );
    case "text":
    case "near":
      return <HitRow hit={row.hit} />;
    case "action":
      return (
        <>
          <Icon icon={iconOf(row.action)} className="text-ink-faint" />
          <span className="min-w-0 truncate font-medium">{row.action.label}</span>
        </>
      );
    case "choice":
      return (
        <>
          <Icon icon={filterIcons[row.group]} className="text-ink-faint" />
          <span dir="auto" className="min-w-0 truncate text-left font-medium">
            {row.label}
          </span>
          {row.hint !== null && (
            <span dir="auto" className="min-w-0 truncate text-xs text-ink-muted shell:max-w-64">
              {row.hint}
            </span>
          )}
        </>
      );
    case "more":
      return (
        <>
          <Icon icon={ChevronsDown} className="text-ink-faint" />
          <span className="min-w-0 truncate text-ink-muted">{row.label}</span>
        </>
      );
  }
}
