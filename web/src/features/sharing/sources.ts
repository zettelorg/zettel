import type { AccessSource } from "@/api/types";

/** What a list is the list of, for the words about where access comes from. */
export interface Here {
  /** Why somebody is on this list itself: "Added on this page". */
  added: string;
  /** The name of the workspace, for "everyone in Family". */
  workspace: string;
}

/**
 * Why somebody has access, for each place it can come from. `name` is the title or the name of
 * that place when the reader may know it, and empty otherwise.
 */
const reasons = {
  here: (_name, { added }) => added,
  page: (title) =>
    title === ""
      ? "Inherited from an untitled page above this one"
      : `Inherited from the page “${title}”`,
  hidden_page: () => "Inherited from a page you cannot open",
  space: (name) => `Inherited from the space “${name}”`,
  hidden_space: () => "Inherited from a space you cannot open",
  group: (name) => `Through the group ${name}`,
  everyone: (_name, { workspace }) => `Through everyone in ${workspace}`,
} satisfies Record<AccessSource["from"], (name: string, here: Here) => string>;

function nameIn(source: AccessSource): string {
  if ("title" in source) return source.title;
  return "name" in source ? source.name : "";
}

/** One line under a name in a share dialog: where that access comes from. */
export function reasonOf(source: AccessSource, here: Here): string {
  return reasons[source.from](nameIn(source), here);
}
