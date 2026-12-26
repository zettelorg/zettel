import type { AccessSource } from "@/api/types";

/**
 * Why somebody has access, for each place it can come from. `name` is the title or the name of
 * that place when the reader may know it, and empty otherwise.
 */
const reasons = {
  here: () => "Added on this page",
  page: (title) =>
    title === ""
      ? "Inherited from an untitled page above this one"
      : `Inherited from the page “${title}”`,
  hidden_page: () => "Inherited from a page you cannot open",
  space: (name) => `Inherited from the space “${name}”`,
  hidden_space: () => "Inherited from a space you cannot open",
  group: (name) => `Through the group ${name}`,
  everyone: () => "Through everyone in the workspace",
} satisfies Record<AccessSource["from"], (name: string) => string>;

function nameIn(source: AccessSource): string {
  if ("title" in source) return source.title;
  return "name" in source ? source.name : "";
}

/** One line under a name in the share dialog: where that access comes from. */
export function reasonOf(source: AccessSource): string {
  return reasons[source.from](nameIn(source));
}
