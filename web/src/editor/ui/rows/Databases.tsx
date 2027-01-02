import type { ReactNode } from "react";

import { useStore } from "../store";
import type { DatabasePlaces } from "./places";

/** What is drawn in the text from outside the editor, as soon as there is any of it. */
export function Databases({
  places,
  draw,
}: {
  places: DatabasePlaces;
  draw: (places: DatabasePlaces) => ReactNode;
}) {
  const isShown = useStore(places.list).length > 0;
  const isAsked = useStore(places.choosing) !== null;
  return isShown || isAsked ? draw(places) : null;
}
