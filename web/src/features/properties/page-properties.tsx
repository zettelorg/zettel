import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { useCallback, useState } from "react";

import { errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageNode, PageProperty, Property, PropertyId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { useTree } from "@/features/tree";
import { atLeastLevel } from "@/features/sharing";
import { FormError, Icon, Popover } from "@/ui";

import { PropertyChooser, type Wanted } from "./chooser";
import { PageLine } from "./page-line";
import { propertiesQuery } from "./queries";
import { UnsavedValues } from "./unsaved";
import { useLeftBehind, usePageValues } from "./use-page-values";
import { cellOf } from "./writes";

const W = "/api/workspaces/{workspace_id}";

/** Where a new property of this page goes: into the database that it is a row of, if the person may change that. */
function useHome(node: PageNode) {
  const tree = useTree();
  const parent = node.parent_page_id;
  const above = tree.status === "ready" && parent !== null ? tree.tree.byId.get(parent) : undefined;
  return above?.kind === "database" && atLeastLevel(above.level, "edit") ? above : null;
}

interface AddProps {
  node: PageNode;
  items: readonly PageProperty[];
  onAdded: (property: Property) => void;
}

/** "Add a property": one that other pages have, or a new one. For a row it is a new column of its database. */
function AddProperty({ node, items, onAdded }: AddProps) {
  const { id: workspace_id, role } = useWorkspace();
  const client = useQueryClient();
  const home = useHome(node);
  const [isOpen, setOpen] = useState(false);
  const [failed, setFailed] = useState<unknown>(null);
  const all = useQuery({ ...propertiesQuery(workspace_id), enabled: isOpen }).data ?? [];
  const has = new Set(items.map(({ id }) => id));
  const add = (property: Property) => {
    setOpen(false);
    onAdded(property);
  };
  const make = (wanted: Wanted) => {
    setFailed(null);
    const made =
      home === null
        ? request(`POST ${W}/properties`, { path: { workspace_id }, body: wanted })
        : request(`POST ${W}/databases/{page_id}/columns`, {
            path: { workspace_id, page_id: home.id },
            body: wanted,
          });
    made.then((property) => {
      void client.invalidateQueries({ queryKey: keys.properties(workspace_id) });
      add(property);
    }, setFailed);
  };
  return (
    <Popover
      open={isOpen}
      onOpenChange={(open) => {
        setOpen(open);
        setFailed(null);
      }}
      aria-label="Add a property"
      className="w-72 p-1.5"
      trigger={
        <button
          type="button"
          className="-ml-1.5 flex h-row items-center gap-2 rounded-sm px-1.5 text-sm text-ink-faint hover:bg-hover hover:text-ink"
        >
          <Icon icon={Plus} />
          Add a property
        </button>
      }
    >
      <PropertyChooser
        // The tags of a page have a line of their own.
        offered={all.filter(({ id, kind }) => !has.has(id) && kind !== "tags")}
        offeredAs="On other pages"
        taken={[...all, ...items].map(({ name }) => name)}
        mayMake={home !== null || role !== "guest"}
        onPick={add}
        onMake={make}
      />
      {failed !== null && <FormError className="mt-1">{errorMessage(failed)}</FormError>}
    </Popover>
  );
}

export interface PagePropertiesProps {
  node: PageNode;
  /** Whether the reader may change the values: not on a page in the trash. */
  editable: boolean;
  /** For a page that has something else to show first: without a property there is not even the way to add one. */
  isQuiet?: boolean;
  /** What the list is called, where two of them are on the screen. */
  label?: string;
}

/**
 * The properties of a page, under its title: each with its name and its value, changed where it stands. Somebody who may
 * only read sees those that have a value, and nothing to press. Without any there is only the quiet way to add one.
 */
export function PageProperties({
  node,
  editable,
  isQuiet = false,
  label = "Properties",
}: PagePropertiesProps) {
  const { asked, items, writes, unsaved } = usePageValues(node.id);
  // Chosen here and without a value so far: the server does not count them to the page yet.
  const [added, setAdded] = useState<readonly Property[]>([]);
  const all: readonly PageProperty[] = [
    ...(items ?? []),
    ...added
      .filter(({ id }) => items?.some((item) => item.id === id) !== true)
      .map((property) => ({ ...property, value: null })),
  ];
  const shown = all.filter(({ kind, value }) => kind !== "tags" && (editable || value !== null));
  const seen = all.flatMap(({ value }) => (value?.kind === "person" ? value.people : []));
  const find = useCallback(
    (cell: string) => {
      const property = items?.find(({ id }) => cellOf(node.id, id) === cell);
      if (property === undefined) return null;
      const { value } = property;
      return { of: { page: node.id, column: property.id }, property, value };
    },
    [items, node.id],
  );
  useLeftBehind(writes, items !== undefined, find);

  if (asked.data === undefined) {
    return asked.error === null ? null : (
      <p className="mt-3 text-xs text-ink-faint">
        The properties of this page could not be loaded.{" "}
        <button
          type="button"
          onClick={() => void asked.refetch()}
          className="rounded-xs underline underline-offset-2 hover:text-ink-muted"
        >
          Try again
        </button>
      </p>
    );
  }
  if ((!editable || isQuiet) && shown.length === 0) return null;
  const changeOf = ({ id, kind, value }: PageProperty) => ({
    page: node.id,
    column: id,
    kind,
    base: value,
  });
  const nameOf = (id: PropertyId | "title") =>
    all.find((one) => one.id === id)?.name ?? "a property";
  return (
    <section aria-label={label} className="mt-4">
      <dl className="grid gap-0.5">
        {shown.map((property) => {
          const change = changeOf(property);
          const cell = cellOf(node.id, property.id);
          return (
            <PageLine
              key={property.id}
              property={property}
              editable={editable}
              seen={seen}
              isNew={added.some(({ id }) => id === property.id)}
              onTyped={(text) => writes.typing(cell, text)}
              onSave={(next) => void writes.write({ ...change, next })}
              onWrong={(typed, why) =>
                writes.hold(
                  { ...change, next: { kind: "text", text: typed } },
                  { is: "wrong", why },
                )
              }
            />
          );
        })}
      </dl>
      <UnsavedValues
        unsaved={unsaved}
        nameOf={({ column }) => nameOf(column)}
        onAgain={({ change }) => void writes.write(change, "anyway")}
        onDrop={({ change }) => writes.drop(change)}
      />
      {editable && (
        <AddProperty
          node={node}
          items={all}
          onAdded={(property) => setAdded((now) => [...now, property])}
        />
      )}
    </section>
  );
}
