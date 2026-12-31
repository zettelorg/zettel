import { describe, expect, it } from "vitest";

import type { ImportOutcome, ImportReport } from "@/api/types";

import { outcomeGap, reportGaps, shownWarnings, tagsToSend } from "./report-math";

const tags = [
  { name: "project", pages: 12 },
  { name: "todo", pages: 30 },
];

const report: ImportReport = {
  source: "trilium",
  notes_in_export: 100,
  importable: 90,
  skipped: 10,
  skipped_by: [{ reason: "script", notes: 10 }],
  clones: 3,
  files: 40,
  unlinked_attachments: 2,
  copied_attachments: 0,
  unresolved_links: 5,
  kept_attributes: 0,
  record_mib: 0,
  by_type: [
    { note_type: "text", importable: 80, skipped: 0 },
    { note_type: "code", importable: 10, skipped: 6 },
    { note_type: "render", importable: 0, skipped: 4 },
  ],
  labels: { is: "shown", tags },
  warnings: [
    { warning: "formatting_lost", count: 30, notes: 1 },
    { warning: "damaged_content", count: 1, notes: 1 },
    { warning: "truncated", count: 2, notes: 0 },
    { warning: "link_removed", count: 0, notes: 0 },
  ],
};

describe("the numbers of a report", () => {
  it("add up when every note is counted once", () => {
    expect(reportGaps(report)).toEqual([]);
  });

  it("are said not to add up when the notes are more than those that come and those that do not", () => {
    expect(reportGaps({ ...report, notes_in_export: 103 })).toEqual([
      "The export has 103 notes, and 90 that become pages and 10 that are left out make 100. The other 3 are not accounted for.",
    ]);
  });

  it("are said not to add up when the types do not make the whole", () => {
    const [text, ...rest] = report.by_type;
    if (text === undefined) throw new Error("no types");
    const gaps = reportGaps({ ...report, by_type: [{ ...text, importable: 79 }, ...rest] });
    expect(gaps).toEqual([
      "The types add up to 89 notes that become pages, and the report counts 90 in all.",
    ]);
  });
});

describe("the numbers of an outcome", () => {
  const outcome: ImportOutcome = {
    imported: 85,
    existing: 4,
    skipped: 10,
    failed: 1,
    warnings: [],
  };

  it("add up to the notes of the export", () => {
    expect(outcomeGap(outcome, report)).toBeNull();
  });

  it("are said not to when a note is missing from them", () => {
    expect(outcomeGap({ ...outcome, imported: 80 }, report)).toBe(
      "The export has 100 notes, and these lines account for 95 of them.",
    );
  });
});

describe("what a report warns of", () => {
  it("is listed by what it means for the pages, the gravest first, and by number within that", () => {
    const groups = shownWarnings(report.warnings);
    expect(groups.map(({ title }) => title)).toEqual([
      "Empty and damaged pages",
      "Kept, and different from the original",
      "Oddities in the export itself",
    ]);
    expect(groups.map(({ lines }) => lines.map(({ count }) => count))).toEqual([[1], [30], [2]]);
  });

  it("leaves out what did not happen", () => {
    const all = shownWarnings(report.warnings).flatMap(({ lines }) => lines);
    expect(all.map(({ warning }) => warning)).not.toContain("link_removed");
  });
});

describe("the tags that are sent", () => {
  const { labels } = report;
  const candidates = labels.is === "shown" ? labels.tags : [];

  it("are all of the report's, in its order, until some are unticked", () => {
    expect(tagsToSend(candidates, [])).toEqual(candidates.map(({ name }) => name));
    expect(tagsToSend(candidates, ["todo", "gone"])).not.toContain("todo");
    expect(tagsToSend(candidates, ["todo", "gone"])).toHaveLength(candidates.length - 1);
  });
});
