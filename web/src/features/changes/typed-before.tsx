import type { GivenUp, Since } from "@/lib/form-draft";

const words: Record<Since, string | null> = {
  as_it_was: null,
  changed:
    "This is what you typed before and did not save. It has been changed by somebody since, so look at it before you save it now.",
};

/**
 * Said under the fields of a form that hold what was typed another day, over something that has
 * changed since: without it, old text would read as how things are now.
 */
export function TypedBefore({ since }: Pick<GivenUp, "since">) {
  const said = words[since];
  return said === null ? null : <p className="text-xs text-pretty text-ink-muted">{said}</p>;
}
