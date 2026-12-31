import { Database } from "lucide-react";
import { useId, useState, type KeyboardEvent, type ReactNode } from "react";

import { limits } from "@/api/limits";
import { fitted, onOneLine } from "@/api/single-line";
import type { DeletedProperty, NewPropertyKind, PageId, Property } from "@/api/types";
import { useTree } from "@/features/tree";
import { cx, Icon } from "@/ui";

import { nextIn } from "./choices";
import { kinds, newKinds } from "./kinds";

/** A property to make, as somebody has put it together. */
export interface Wanted {
  name: string;
  kind: NewPropertyKind;
  relates_to?: PageId;
}

interface Row {
  id: string;
  group: string;
  look: ReactNode;
  run: () => void;
}

export interface PropertyChooserProps {
  /** Those that are there already and could be shown here. */
  offered: readonly Property[];
  /** What the group of those is called. */
  offeredAs: string;
  /** Those that were deleted not long ago and can be brought back. */
  deleted?: readonly DeletedProperty[];
  onRestore?: (property: DeletedProperty) => void;
  /** Names that a new one may not have. */
  taken: readonly string[];
  mayMake: boolean;
  onPick: (property: Property) => void;
  onMake: (wanted: Wanted) => void;
}

/** The name, or the same with a number behind it if there is one of that name. */
export function freeName(name: string, taken: readonly string[]): string {
  const used = new Set(taken.map((one) => one.toLowerCase()));
  let free = name;
  for (let n = 2; used.has(free.toLowerCase()); n += 1) free = `${name} ${n}`;
  return free;
}

const has = (name: string, words: string) => name.toLowerCase().includes(words.toLowerCase());

/**
 * Chooses a property that is there, or makes one: a name, if somebody wants to say one, and then its kind. One field and
 * one list under it, so that the keyboard goes through everything with the arrows.
 */
export function PropertyChooser(props: PropertyChooserProps) {
  const { offered, offeredAs, deleted = [], taken, mayMake, onPick, onRestore, onMake } = props;
  const listId = useId();
  const tree = useTree();
  const [typed, setTyped] = useState("");
  const [marked, setMarked] = useState(0);
  // A relation is about the rows of one database, or about any page: that is asked last.
  const [relation, setRelation] = useState<string | null>(null);
  const name = onOneLine(typed).trim();

  const known = offered
    .filter((property) => has(property.name, name))
    .map((property): Row => {
      const { icon } = kinds[property.kind];
      const look = <Look icon={<Icon icon={icon} />} text={property.name} />;
      return { id: property.id, group: offeredAs, look, run: () => onPick(property) };
    });
  const fresh = (mayMake ? newKinds : []).map((kind): Row => {
    const { name: kindName, hint, icon } = kinds[kind];
    const called = freeName(fitted(name || kindName, limits.property_name_chars).text, taken);
    return {
      id: kind,
      group: name === "" ? "New property" : `Make “${name}” as`,
      look: <Look icon={<Icon icon={icon} />} text={kindName} hint={hint} />,
      run: () => (kind === "relation" ? setRelation(called) : onMake({ name: called, kind })),
    };
  });
  const databases = tree.status === "ready" ? [...tree.tree.byId.values()] : [];
  const targets = (called: string): Row[] => [
    {
      id: "any",
      group: "Which pages can it name?",
      look: <Look icon={null} text="Any page" />,
      run: () => onMake({ name: called, kind: "relation" }),
    },
    ...databases
      .filter(({ kind, title }) => kind === "database" && has(title, name))
      .map(({ id, title, icon }): Row => ({
        id,
        group: "Rows of a database",
        look: <Look icon={icon ?? <Icon icon={Database} />} text={title || "Untitled"} />,
        run: () => onMake({ name: called, kind: "relation", relates_to: id }),
      })),
  ];
  const gone = deleted
    .filter((property) => has(property.name, name))
    .map((property): Row => {
      const { icon } = kinds[property.kind];
      const look = <Look icon={<Icon icon={icon} />} text={property.name} hint="Bring back" />;
      return { id: property.id, group: "Deleted", look, run: () => onRestore?.(property) };
    });
  const rows = relation === null ? [...known, ...fresh, ...gone] : targets(relation);
  const at = Math.min(marked, Math.max(0, rows.length - 1));

  const run = (row: Row | undefined) => {
    row?.run();
    setTyped("");
    setMarked(0);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const by = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : null;
    if (by === null && event.key !== "Enter") return;
    event.preventDefault();
    if (by === null) run(rows[at]);
    else setMarked(nextIn(at, by, rows.length));
  };
  return (
    <>
      <input
        type="text"
        role="combobox"
        aria-label={relation === null ? "Name of the property" : "Find a database"}
        aria-expanded={rows.length > 0}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={rows.length > 0 ? `${listId}-${at}` : undefined}
        autoComplete="off"
        dir="auto"
        placeholder={relation === null ? "Name" : "Find a database"}
        value={typed}
        onChange={(event) => {
          setTyped(event.target.value);
          setMarked(0);
        }}
        onKeyDown={onKeyDown}
        className="h-control w-full border-b border-line bg-transparent px-2 text-sm outline-none pointer-coarse:text-body"
      />
      <div
        id={listId}
        role="listbox"
        aria-label="Properties"
        // Every kind fits, so that nobody has to find out that there are more.
        style={{ maxHeight: "21rem" }}
        className="mt-1 overflow-y-auto"
      >
        {rows.map((row, index) => (
          <div key={row.id} className="contents">
            {rows[index - 1]?.group !== row.group && (
              <p aria-hidden="true" className="px-2 pt-2 pb-1 text-xs font-semibold text-ink-faint">
                {row.group}
              </p>
            )}
            <button
              type="button"
              id={`${listId}-${index}`}
              role="option"
              tabIndex={-1}
              aria-selected={index === at}
              onMouseDown={(event) => event.preventDefault()}
              onPointerMove={() => setMarked(index)}
              onClick={() => run(row)}
              className={cx(
                "flex min-h-control w-full cursor-default items-center gap-2 rounded-sm px-2 py-1 text-start outline-none select-none",
                index === at && "bg-hover",
              )}
            >
              {row.look}
            </button>
          </div>
        ))}
      </div>
    </>
  );
}

function Look({ icon, text, hint }: { icon: ReactNode; text: string; hint?: string }) {
  return (
    <>
      <span aria-hidden="true" className="grid size-4 shrink-0 place-items-center text-ink-muted">
        {icon}
      </span>
      <bdi className="truncate">{text}</bdi>
      {hint !== undefined && (
        <span className="ml-auto truncate pl-3 text-xs text-ink-muted">{hint}</span>
      )}
    </>
  );
}
