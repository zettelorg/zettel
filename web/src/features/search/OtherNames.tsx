import { useEffect, useRef, useState, type SubmitEvent } from "react";

import { request } from "@/api/request";
import type { AccessLevel, OtherName, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Failures, useChange, useNamesToAdd } from "@/features/changes";
import { called, sentenceStart } from "@/features/tree";
import { Button, Tag, TextField } from "@/ui";

import { focusStill } from "@/lib/focus";
import { refusalOf, tidy } from "./other-names";

/** Who may say what else a page is called: whoever may change its title. */
const mayEdit = {
  view: false,
  comment: false,
  edit: true,
  full: true,
} as const satisfies Record<AccessLevel, boolean>;

/**
 * The names as they will be when every change that is on its way has been answered. Each change
 * sends the whole list, so the next one is built on this, and not on what the page still says:
 * taking away "One" and then "Two" would otherwise bring "One" back.
 */
interface Ahead {
  names: readonly OtherName[];
  /** How many changes are on their way. */
  flying: number;
  /** What the page said when the last of them was answered. */
  of: readonly OtherName[];
}

/** A change of the names, which sends the whole list. */
interface NewList {
  names: OtherName[];
  /** The list that it was made from. The server refuses it over any other: somebody may have added a name to that. */
  over: readonly OtherName[];
  /** The one that somebody typed for it, or `null` when one is taken away. */
  added: OtherName | null;
}

export interface OtherNamesProps {
  page: Pick<PageNode, "id" | "title" | "other_names" | "level">;
}

/**
 * What else a page is called, with a way to add a name and to take one away, for the page's menu.
 * Each change is sent by itself, one after the other, and shows at once. When the last one is
 * answered the names are the server's again, and a change that was refused is taken back.
 */
export function OtherNames({ page }: OtherNamesProps) {
  const { id } = useWorkspace();
  const toAdd = useNamesToAdd(`other-name:${page.id}`);
  const { typed } = toAdd;
  const [refusal, setRefusal] = useState<string | null>(null);
  const [ahead, setAhead] = useState<Ahead | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const said = useRef(page.other_names);
  useEffect(() => {
    said.current = page.other_names;
  });
  // The page has said something new since the last answer: what it says counts again.
  if (ahead?.flying === 0 && ahead.of !== page.other_names) setAhead(null);
  const change = useChange({
    send: ({ names, over }: NewList) =>
      request("PATCH /api/workspaces/{workspace_id}/pages/{page_id}", {
        path: { workspace_id: id, page_id: page.id },
        body: { other_names: names, expected_other_names: [...over] },
      }),
    notDone: () => `The other names of ${called(page)} were not changed.`,
    row: () => page.id,
    scope: `other-names:${page.id}`,
    settled: (answer, error, { added }) => {
      if (added !== null) toAdd.ended(added, error === null ? "added" : "not_added");
      setAhead((was) => {
        if (was === null || was.flying > 1)
          return was === null ? null : { ...was, flying: was.flying - 1 };
        // The last one: the server's list, or after a refusal the page's own again.
        if (error !== null || answer === undefined) return null;
        return { names: answer.other_names, flying: 0, of: said.current };
      });
    },
  });
  const names = ahead?.names ?? page.other_names;
  const editable = mayEdit[page.level];
  const send = (next: OtherName[], added: OtherName | null) => {
    setAhead((was) => ({ names: next, flying: (was?.flying ?? 0) + 1, of: page.other_names }));
    change.mutate({ names: next, over: names, added });
  };

  const add = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = tidy(typed);
    const why = refusalOf(name, names, page.title);
    setRefusal(why);
    if (why !== null) return;
    toAdd.sent(name);
    send([...names, name], name);
  };

  return (
    <div className="flex flex-col gap-2">
      <Failures of={change.failures} />
      {names.length > 0 && (
        <ul aria-label={`What else ${called(page)} is called`} className="flex flex-wrap gap-1.5">
          {names.map((name) => (
            <li key={name} className="min-w-0">
              {editable ? (
                <Tag
                  onRemove={() => {
                    send(
                      names.filter((other) => other !== name),
                      null,
                    );
                    // The button is gone with the name: the field is where to go on.
                    focusStill(field.current);
                  }}
                  removeLabel={`Remove the name ${name}`}
                >
                  <span dir="auto">{name}</span>
                </Tag>
              ) : (
                <Tag>
                  <span dir="auto">{name}</span>
                </Tag>
              )}
            </li>
          ))}
        </ul>
      )}
      {editable ? (
        <form onSubmit={add} className="flex items-end gap-2">
          <TextField
            ref={field}
            label="Other names"
            hideLabel={false}
            description="Search finds the page by these too, such as “Vacation” for “Annual leave”."
            value={typed}
            onChange={(event) => {
              toAdd.type(event.target.value);
              setRefusal(null);
            }}
            error={refusal}
            className="min-w-0 flex-1"
          />
          {/* Not held while a name is on its way: Enter would then do nothing with the next one. */}
          <Button type="submit" variant="soft">
            Add name
          </Button>
        </form>
      ) : (
        names.length === 0 && (
          <p className="text-sm text-ink-muted">
            {sentenceStart(called(page))} has no other names.
          </p>
        )
      )}
    </div>
  );
}
