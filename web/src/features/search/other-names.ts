import { limits } from "@/api/limits";

/**
 * The other names of a page: what else people call it, such as "Vacation" for "Annual leave".
 * Search finds the page by them as by its title.
 */

/** Why a name cannot be added, in words, or `null` when it can. */
export function refusalOf(typed: string, names: readonly string[], title: string): string | null {
  const name = typed.trim();
  const same = (other: string) => other.toLocaleLowerCase() === name.toLocaleLowerCase();
  if (name === "") return "Type a name first.";
  if (Array.from(name).length > limits.other_name_chars) {
    return `A name can have ${limits.other_name_chars} characters at most.`;
  }
  if (same(title)) return "That is the title already.";
  if (names.some(same)) return "The page has that name already.";
  if (names.length >= limits.other_names) {
    return `A page can have ${limits.other_names} other names. Remove one first.`;
  }
  return null;
}

/** A name as it is kept: on one line, without space around it. */
export const tidy = (typed: string) => typed.replace(/\s+/g, " ").trim();
