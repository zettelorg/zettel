import { UNTITLED } from "@/features/tree";

export { called, UNTITLED } from "@/features/tree";

/** The title of a page as it is shown where it cannot be typed over. */
export const shownName = (title: string) => (title.trim() === "" ? UNTITLED : title.trim());
