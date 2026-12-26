import {
  House,
  LogOut,
  MailPlus,
  Moon,
  Plus,
  SlidersHorizontal,
  Sun,
  Trash2,
  UserRound,
  type LucideIcon,
} from "lucide-react";
import { Fragment } from "react";

import { shortPath } from "@/features/home";
import { PageGlyph, UNTITLED } from "@/features/tree";
import { fromNow } from "@/lib/from-now";
import { cx, Icon } from "@/ui";

import { actionIds, isOffer, type Action, type ActionId } from "./actions";
import { fromFirstMark, marked } from "./marks";
import type { PageRow, Row } from "./rows";

const actionIcons = {
  new_page_here: Plus,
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

/**
 * A title with what was found in it marked, cut off at its end whichever way its script runs. A
 * long one whose match the row would cut off is shown from a little before the match on: what was
 * found is what the person looks for. A screen reader gets the title whole.
 */
function Title({ title, marks }: Pick<PageRow["page"], "title"> & Pick<PageRow, "marks">) {
  const part = fromFirstMark(title, marks);
  const pieces = marked(part.title, part.marks).map(({ text, mark }, at) =>
    // Pieces never change places: a title is drawn anew when its marks change.
    mark ? <mark key={at}>{text}</mark> : <Fragment key={at}>{text}</Fragment>,
  );
  return (
    <span
      dir="auto"
      className={cx("min-w-0 truncate text-left font-medium", title === "" && "text-ink-faint")}
    >
      {title === "" && UNTITLED}
      {part.cut && <span className="sr-only">{title}</span>}
      {part.cut ? <span aria-hidden="true">…{pieces}</span> : pieces}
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
      return (
        <>
          <PageGlyph icon={row.page.icon} />
          <Title title={row.page.title} marks={row.marks} />
          <Place row={row} now={now} />
        </>
      );
    case "action":
      return (
        <>
          <Icon icon={iconOf(row.action)} className="text-ink-faint" />
          <span className="min-w-0 truncate font-medium">{row.action.label}</span>
        </>
      );
  }
}
