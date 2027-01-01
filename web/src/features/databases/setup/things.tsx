import { useQuery } from "@tanstack/react-query";
import { ChevronDown } from "lucide-react";
import { useMemo, useState } from "react";

import { thingsIn } from "@/api/values";
import type { Property } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { namedThing, pageNamesQuery, useSource, ValueEditor, valueOf } from "@/features/properties";
import { Button, Icon } from "@/ui";

import { focusStill } from "@/lib/focus";
import { useShown } from "../context";
import { peopleIn } from "../rows/people";
import type { BesideProps } from "./filters";
import { besideText } from "./tests";

/**
 * The things that a test names, chosen from the same list as in a cell. All of them stay in it until somebody takes them out: the
 * list offers only some of the pages, and a guest is not told who everybody is.
 */
export function Things({ test, property, onValue }: BesideProps & { property: Property }) {
  const { database, rows } = useShown();
  const { id: workspace } = useWorkspace();
  const [box, setBox] = useState<HTMLElement | null>(null);
  const [isOpen, setOpen] = useState(false);
  // However many a cell holds, a test can name several.
  const several = {
    ...property,
    kind: property.kind === "select" ? "multi_select" : property.kind,
  } as const;
  const seen = useMemo(() => peopleIn(database, rows), [database, rows]);
  const { items } = useSource(property, "", seen);
  const ids = (Array.isArray(test.value) ? test.value : [test.value]).map(String);
  const isOffered = (id: string) => items.some((item) => item.id === id);
  const others = property.kind === "relation" ? ids.filter((id) => !isOffered(id)) : [];
  const pages = useQuery(pageNamesQuery(workspace, others)).data;
  const titleOf = (id: string) =>
    pages === undefined
      ? "…"
      : (pages.find((page) => page.id === id)?.title ?? "A page that is gone");
  const chosen = ids.map((id) => ({
    id,
    thing: items.find((item) => item.id === id) ?? namedThing(several.kind, id, titleOf(id)),
  }));
  const value = valueOf(
    several.kind,
    chosen.flatMap(({ thing }) => thing ?? []),
    null,
  );
  // A program can have said something that is no id, such as "me".
  const said = chosen.flatMap(({ id, thing }) => (thing === null ? [id] : []));
  const names = besideText(
    test,
    property,
    (id) => chosen.find((one) => one.id === id)?.thing?.name ?? id,
  );
  return (
    <div ref={setBox} className="min-w-0">
      <Button
        aria-label={`Compare ${property.name} with: ${names || "Choose…"}`}
        onClick={() => setOpen(true)}
        className="w-full justify-between"
        iconEnd={<Icon icon={ChevronDown} size="sm" />}
      >
        <span className="flex-1 truncate text-left">{names || "Choose…"}</span>
      </Button>
      {isOpen && (
        <ValueEditor
          property={several}
          value={value}
          now={() => value}
          wish={() => () => true}
          start={null}
          label={`What to compare ${property.name} with`}
          seen={seen}
          anchor={box}
          mayMake={false}
          onTyped={() => undefined}
          onGone={() => undefined}
          onWrong={() => undefined}
          onSave={(next) => onValue([...said, ...(next === null ? [] : (thingsIn(next) ?? []))])}
          onEnd={(onward) => {
            setOpen(false);
            if (onward !== "away") focusStill(box?.querySelector("button"));
          }}
        />
      )}
    </div>
  );
}
