import { errorMessage } from "@/api/errors";
import { limits } from "@/api/limits";
import type { GroupKey, PageId, Property, RowsGroup } from "@/api/types";
import { holdsSeveral, sayValue } from "@/api/values";
import { TITLE, valueText } from "@/features/properties";
import { showToast } from "@/ui";

import { useShown } from "./context";
import { nameOfGroup } from "./group-name";
import { standsAt, togetherAt } from "./rows/place";
import type { SheetView } from "./rows/sheet";
import type { ShownSet, Spot } from "./rows/shown";
import { aboutIn } from "./setup/tests";

/** A row that a person puts somewhere: from which list, into which one, and where there. */
export interface PutRow {
  id: PageId;
  from: GroupKey;
  set: GroupKey;
  spot: Spot;
  /** The lists as the person saw them when they let it go. */
  sets: readonly ShownSet[];
}

/** What a row has of the property that the rows are grouped by: the value of the group that it is taken from, and with it the others that it can hold. */
const seenIn = (rows: SheetView, id: PageId, property: Property, from: RowsGroup | null) =>
  holdsSeveral[property.kind] ? sayValue(rows.valueOf(id, property.id)) : (from?.value ?? "");

/**
 * Rows that a person puts in another place, with the pointer, the keys or a menu, in a table or on a board. In another group
 * a row gets the value of that group. Among the rows of its own list it has a place only where nothing sorts them.
 */
export function usePut() {
  const { database, view, own, setOwn, sheet, rows, desk, say } = useShown();
  const sorts = own.sorts ?? view.sorts;
  const isOrdered = sorts.length === 0;
  const property = database.columns.find(({ id }) => id === view.group_by);

  const titleOf = (id: PageId) => valueText(sheet.view().valueOf(id, TITLE)) || "Untitled";
  const nameOf = (set: GroupKey) => {
    const group = sheet.view().sets.find(({ key }) => key === set)?.group;
    return group == null ? "" : nameOfGroup(group, property);
  };

  /** By what the rows are sorted, in words, or `null` where people give them their order by hand. */
  const sortedBy = isOrdered
    ? null
    : sorts
        .map((sort) => {
          const column = aboutIn(database, sort);
          return column === undefined ? "something else" : (column?.name ?? "Name");
        })
        .join(", ");
  const unsort = () => setOwn((now) => ({ ...now, sorts: [] }));
  /** No row has a place of its own where something sorts them: says so, with the way to change that for oneself. */
  const refuse = () =>
    showToast({
      title: `The rows are sorted by ${sortedBy ?? ""}`,
      description:
        "So a row cannot be put between two others. Without the sorting, for you alone, the rows are in the order that people gave them.",
      action: { label: "Remove the sorting", onClick: unsort },
    });

  /** Says where a row is now. In an order that nobody gives by hand there is no number to say. */
  const tell = (id: PageId, from: GroupKey, set: GroupKey) => {
    const title = titleOf(id);
    const { ids = [], count = 0 } = sheet.view().sets.find(({ key }) => key === set) ?? {};
    const at = ids.indexOf(id);
    if (set !== from) say(`${title} is in ${nameOf(set)} now.`);
    else if (at >= 0) say(`${title} is row ${at + 1} of ${count} now.`);
    else say(`${title} is the last row now.`);
  };

  /** Returns whether anything is another way now. */
  const put = ({ id, from, set, spot, sets }: PutRow): boolean => {
    const into = sets.find(({ key }) => key === set)?.group ?? null;
    const old = sets.find(({ key }) => key === from)?.group ?? null;
    if (set === from) {
      if (standsAt(sets, set, id, spot)) return false;
      if (!isOrdered) {
        refuse();
        return false;
      }
    } else if (property === undefined || into === null) return false;
    const title = titleOf(id);
    // Nobody can be asked to move these, so nothing may say that they have moved.
    if (sheet.view().rowOf(id) === undefined) {
      say("This row is not here any more.");
      return false;
    }
    if (desk.pageOf(id) === null) {
      showToast({ title: `“${title}” is not stored yet`, description: "Move it once it is." });
      return false;
    }
    desk
      .move(sheet, id, {
        set,
        to:
          property === undefined || into === null
            ? null
            : { property, group: into, seen: seenIn(rows, id, property, old) },
        from: old,
        spot,
        isOrdered,
      })
      .catch((error: unknown) =>
        showToast({
          title: `“${title}” was not moved`,
          description: errorMessage(error),
          tone: "danger",
        }),
      );
    tell(id, from, set);
    return true;
  };
  /** The same for rows that stand one below the other and stay in their list. */
  const putMany = (
    ids: readonly PageId[],
    { set, spot, sets, count }: Pick<PutRow, "set" | "spot" | "sets"> & { count: number },
  ) => {
    if (!isOrdered) {
      refuse();
      return false;
    }
    const { isMoved, above } = togetherAt(sets, set, ids, spot);
    if (!isMoved) return false;
    if (count > limits.several_pages) {
      showToast({
        title: `At most ${limits.several_pages} rows can be moved at once`,
        description: `${count} are marked, and none of them was moved. Mark fewer.`,
      });
      return false;
    }
    if (count > ids.length) {
      showToast({
        title: "Not all of these rows are loaded yet",
        description: "None of them was moved. Scroll through them once, and mark them again.",
      });
      return false;
    }
    // All of them go, or none: what says that they have moved has to be so for each.
    if (ids.some((id) => sheet.view().rowOf(id) === undefined)) {
      say("One of these rows is not here any more.");
      return false;
    }
    const unmade = ids.find((id) => desk.pageOf(id) === null);
    if (unmade !== undefined) {
      showToast({
        title: `“${titleOf(unmade)}” is not stored yet`,
        description: "Move the rows once it is.",
      });
      return false;
    }
    desk.moveMany(sheet, ids, set, spot).catch((error: unknown) =>
      showToast({
        title: `${ids.length} rows were not moved`,
        description: errorMessage(error),
        tone: "danger",
      }),
    );
    say(
      above === null
        ? `${ids.length} rows are the last rows now.`
        : `${ids.length} rows are rows ${above + 1} to ${above + ids.length} now.`,
    );
    return true;
  };
  return { put, putMany, nameOf, titleOf, isOrdered, sortedBy, unsort, refuse };
}

export type Put = ReturnType<typeof usePut>;
