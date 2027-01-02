import { useEffect, useEffectEvent } from "react";

import type { View } from "@/api/types";
import { later } from "@/lib/later";
import { Lost } from "@/ui";

import { TableView } from "./table/table-view";
import { Waiting } from "./waiting";

const useBoard = later(() => import("./board/board-view"));
const useCalendar = later(() => import("./calendar/calendar-view"));

interface LayoutProps {
  layout: View["layout"];
  /** What stands there is as high as it is going to be. */
  onDrawn: () => void;
}

/** Beside a layout, whose code can come later than the rows: this is there when that is. */
function Arrived({ onDrawn }: Pick<LayoutProps, "onDrawn">) {
  const drawn = useEffectEvent(onDrawn);
  useEffect(() => drawn(), []);
  return null;
}

function Board({ onDrawn }: Pick<LayoutProps, "onDrawn">) {
  const code = useBoard();
  if (code.is === "coming") return <Waiting />;
  if (code.is === "lost") return <Lost code={code}>The board could not be loaded.</Lost>;
  return (
    <>
      <code.parts.BoardView />
      <Arrived onDrawn={onDrawn} />
    </>
  );
}

function Calendar({ onDrawn }: Pick<LayoutProps, "onDrawn">) {
  const code = useCalendar();
  if (code.is === "coming") return <Waiting />;
  if (code.is === "lost") return <Lost code={code}>The calendar could not be loaded.</Lost>;
  return (
    <>
      <code.parts.CalendarView />
      <Arrived onDrawn={onDrawn} />
    </>
  );
}

/** The rows, as the view shows them. */
export function Layout({ layout, onDrawn }: LayoutProps) {
  switch (layout) {
    case "table":
      return (
        <>
          <TableView />
          <Arrived onDrawn={onDrawn} />
        </>
      );
    case "board":
      return <Board onDrawn={onDrawn} />;
    case "calendar":
      return <Calendar onDrawn={onDrawn} />;
  }
}
