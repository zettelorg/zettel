import { useEffect, useEffectEvent, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";

import type { PageNode } from "@/api/types";
import type { DatabasePlaces } from "@/editor";
import { later, type Later } from "@/lib/later";
import { Lost, showToast } from "@/ui";

import type { RowsBeside, TextDatabasesProps } from "./text-databases";

/** What shows databases, which no page needs that has none. If it does not come, the page is there without the rows. */
const useParts = later(() => import("./database-parts"));

interface DatabasePageProps extends RowsBeside {
  node: PageNode;
  editable: boolean;
}

/** The rows of the database that the page is. */
export function DatabasePage(props: DatabasePageProps) {
  const code = useParts();
  if (code.is === "here") return <code.parts.DatabasePage {...props} />;
  return code.is === "lost" ? <Lost code={code}>The rows could not be loaded.</Lost> : null;
}

/** The databases in the text of a page. */
export function TextDatabases(props: TextDatabasesProps) {
  const code = useParts();
  if (code.is === "here") return <code.parts.TextDatabases {...props} />;
  return code.is === "lost" ? <NoRows places={props.places} code={code} /> : null;
}

interface NoRowsProps {
  places: DatabasePlaces;
  code: Extract<Later<unknown>, { is: "lost" }>;
}

/** Says it in each place where rows would be. Whoever wants to choose a database hears it, and is back in the text. */
function NoRows({ places, code }: NoRowsProps) {
  const list = useSyncExternalStore(places.list.subscribe, places.list.get);
  const choosing = useSyncExternalStore(places.choosing.subscribe, places.choosing.get);
  const giveUp = useEffectEvent(() => {
    if (choosing === null) return;
    choosing(null);
    showToast({
      title: "The databases could not be loaded",
      description: "Try again in a moment. If that does not help, reload the page.",
      tone: "danger",
    });
    // The next time somebody wants one it may be there.
    code.again();
  });
  useEffect(() => giveUp(), [choosing]);
  return list.map((place) =>
    createPortal(
      <Lost code={code}>The rows could not be loaded.</Lost>,
      place.element,
      String(place.key),
    ),
  );
}
