import type {
  ImportOutcome,
  ImportReport,
  ImportWarning,
  TagCandidate,
  WarningTotal,
} from "@/api/types";

import { counted } from "./numbers";
import { warningGroups, warningWords } from "./words";

/**
 * Whether the numbers of a report make a whole. They should: every note is counted once. When
 * they do not, the screen says so instead of showing a sum that is not one.
 */
export function reportGaps(report: ImportReport): string[] {
  const gaps: string[] = [];
  const { notes_in_export: all, importable, skipped, by_type: types } = report;
  const accounted = importable + skipped;
  if (accounted !== all) {
    gaps.push(
      `The export has ${counted(all)} notes, and ${counted(importable)} that become pages and ${counted(skipped)} that are left out make ${counted(accounted)}. The other ${counted(Math.abs(all - accounted))} are not accounted for.`,
    );
  }
  const sum = (pick: (type: (typeof types)[number]) => number) =>
    types.reduce((total, type) => total + pick(type), 0);
  const [coming, left] = [sum((type) => type.importable), sum((type) => type.skipped)];
  if (coming !== importable) {
    gaps.push(
      `The types add up to ${counted(coming)} notes that become pages, and the report counts ${counted(importable)} in all.`,
    );
  }
  if (left !== skipped) {
    gaps.push(
      `The types add up to ${counted(left)} notes that are left out, and the report counts ${counted(skipped)} in all.`,
    );
  }
  return gaps;
}

/** The same for what became of the notes: each is in exactly one of the four numbers. */
export function outcomeGap(outcome: ImportOutcome, report: ImportReport): string | null {
  const accounted = outcome.imported + outcome.existing + outcome.skipped + outcome.failed;
  if (accounted === report.notes_in_export) return null;
  return `The export has ${counted(report.notes_in_export)} notes, and these lines account for ${counted(accounted)} of them.`;
}

export interface WarningLine {
  warning: ImportWarning;
  what: string;
  /** How often, and in how many notes: 0 for what is about none. */
  count: number;
  notes: number;
}

export interface WarningGroupShown {
  title: string;
  lines: WarningLine[];
}

const isMinor = ({ warning }: WarningLine): boolean => warning === "comment_removed";

/** The warnings that happened, under the headings they belong to, the most frequent first. */
export function shownWarnings(warnings: readonly WarningTotal[]): WarningGroupShown[] {
  const happened = warnings.filter(({ count }) => count > 0);
  return warningGroups.flatMap(({ group, title }) => {
    const lines = happened
      .filter(({ warning }) => warningWords[warning].group === group)
      .map((total) => ({ ...total, what: warningWords[total.warning].what }))
      .sort((one, other) => other.count - one.count)
      // There are often very many, and nearly all are marks of the software of a web page.
      .toSorted((one, other) => Number(isMinor(one)) - Number(isMinor(other)));
    return lines.length === 0 ? [] : [{ title, lines }];
  });
}

/**
 * The names that become tags: those of the report that were not unticked. A label is ticked until
 * somebody says otherwise, also one that a later report has and an earlier one had not.
 */
export function tagsToSend(
  candidates: readonly TagCandidate[],
  unticked: readonly string[],
): string[] {
  const left = new Set(unticked);
  return candidates.map(({ name }) => name).filter((name) => !left.has(name));
}
