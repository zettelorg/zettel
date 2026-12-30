import type { Named } from "./page-names";
import type { SpaceChoice } from "./use-spaces";

export type NameOf = (id: string | null) => Named;

/** What a line needs to know besides itself. */
export interface Around {
  nameOf: NameOf;
  /** The person's spaces, or `undefined` as long as they are not known. */
  spaces: readonly SpaceChoice[] | undefined;
}
