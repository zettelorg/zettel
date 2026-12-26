import type { PageId, ParentRef } from "@/api/types";

export interface PagePickerProps {
  /** The person chose where a page is to go: the top of a space, or another page. */
  onPick(parent: ParentRef): void;
  /** A page that cannot be chosen, with everything below it: the one that is being moved. */
  exclude: PageId | null;
}

/** The spaces and pages of the workspace, to choose one that a page goes into. */
export function PagePicker(_props: PagePickerProps) {
  return null;
}
