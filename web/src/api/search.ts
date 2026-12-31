import { parseText } from "./boundary";
import { limits } from "./limits";
import type { Day, PageId, SearchRequest, SpaceId, TagId, UserId } from "./types";

/** Some days in UTC, as somebody says them. A request has the first and the last of them. */
export type DateRange =
  | { range: "today" }
  /** Today and the days before it, so many in all. */
  | { range: "last_days"; days: number }
  /** Both days are part of it. */
  | { range: "between"; from: Day; to: Day };

/** One thing that somebody narrows a search by, as the app thinks of it. */
export type SearchFilter =
  /** Pages below this one, at any depth. */
  | { filter: "below"; page_id: PageId }
  | { filter: "space"; space_id: SpaceId }
  | { filter: "tag"; tag_id: TagId }
  | { filter: "created_by"; user_id: UserId }
  | { filter: "edited"; within: DateRange }
  | { filter: "created"; within: DateRange }
  | { filter: "title_only" };

/** What a request says about them. */
type SaidFilters = Pick<
  SearchRequest,
  | "below_page_ids"
  | "space_ids"
  | "tag_ids"
  | "tags"
  | "created_by_ids"
  | "created_by"
  | "edited_from"
  | "edited_to"
  | "created_from"
  | "created_to"
  | "title_only"
>;

const DAY_MS = 24 * 60 * 60 * 1000;

/** The day that a moment is in, by the server's clock, which is in UTC. `null` outside of the calendar. */
const dayAt = (at: number): Day | null => parseText("Day", new Date(at).toISOString().slice(0, 10));

/** The first and the last day of a range at the time `now`. One that goes up to today has no last day. */
export function daysOf(within: DateRange, now: number): { from: Day | null; to: Day | null } {
  switch (within.range) {
    case "today":
      return { from: dayAt(now), to: null };
    case "last_days":
      return { from: dayAt(now - (within.days - 1) * DAY_MS), to: null };
    case "between":
      return within;
  }
}

/**
 * The filters in the words of a request: the one way from the app's own idea of them to a body. Several of a kind
 * widen each other, but of days a request has one span, so the last one counts.
 */
export function sayFilters(
  filters: readonly SearchFilter[],
  now: number = Date.now(),
): SaidFilters {
  const ids = <Id>(idOf: (filter: SearchFilter) => Id | null): Id[] =>
    filters
      .map(idOf)
      .filter((id) => id !== null)
      .slice(0, limits.search_named);
  const span = (kind: "edited" | "created") => {
    const last = filters.findLast((filter) => filter.filter === kind);
    return last !== undefined && "within" in last
      ? daysOf(last.within, now)
      : { from: null, to: null };
  };
  const [edited, created] = [span("edited"), span("created")];
  return {
    below_page_ids: ids((it) => (it.filter === "below" ? it.page_id : null)),
    space_ids: ids((it) => (it.filter === "space" ? it.space_id : null)),
    tag_ids: ids((it) => (it.filter === "tag" ? it.tag_id : null)),
    tags: [],
    created_by_ids: ids((it) => (it.filter === "created_by" ? it.user_id : null)),
    created_by: [],
    ...(edited.from !== null && { edited_from: edited.from }),
    ...(edited.to !== null && { edited_to: edited.to }),
    ...(created.from !== null && { created_from: created.from }),
    ...(created.to !== null && { created_to: created.to }),
    title_only: filters.some(({ filter }) => filter === "title_only"),
  };
}
