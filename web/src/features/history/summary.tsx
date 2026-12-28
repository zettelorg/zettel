import type { CompareWith } from "@/api/types";
import { Icon } from "@/ui";

import { totalOf, type Counts, type Mark } from "./changes";
import { markIcons } from "./changes-view";

/** What the text is compared with, as the person chose it: `last` is the page now, with its newest version. */
export type Against = CompareWith | "last";

const lead: Record<Against, string> = {
  before: "In this version:",
  now: "On the page since:",
  last: "Since the last version:",
};

const same: Record<Against, string> = {
  before: "No block is different from the version before.",
  now: "The page now has the same blocks as this version.",
  last: "No block is different from the last version.",
};

const order: readonly Mark[] = ["added", "removed", "changed", "moved"];

const inks: Record<Mark, string> = {
  added: "text-ok",
  removed: "text-danger",
  changed: "text-warn",
  moved: "text-tag-blue-ink",
};

const whole = new Intl.NumberFormat();

/**
 * How many blocks are different, each kind with the sign that marks it in the text: the legend of
 * the marks, and the first thing a screen reader hears of a version.
 */
export function Summary({ counts, against }: { counts: Counts; against: Against }) {
  if (totalOf(counts) === 0) {
    return (
      <p role="status" className="text-sm text-ink-muted">
        {same[against]}
      </p>
    );
  }
  return (
    <p role="status" className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-ink-muted">
      <span>{lead[against]}</span>
      {order
        .filter((mark) => counts[mark] > 0)
        .map((mark) => (
          <span key={mark} className="inline-flex items-center gap-1 whitespace-nowrap text-ink">
            <Icon icon={markIcons[mark]} size="sm" strokeWidth={2.2} className={inks[mark]} />
            {whole.format(counts[mark])} {mark}
          </span>
        ))}
    </p>
  );
}
