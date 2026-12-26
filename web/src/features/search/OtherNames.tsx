import { useState, type SubmitEvent } from "react";

import { request } from "@/api/request";
import type { AccessLevel, OtherName, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Failures, useChange } from "@/features/changes";
import { called, sentenceStart } from "@/features/tree";
import { Button, Tag, TextField } from "@/ui";

import { refusalOf, tidy } from "./other-names";

/** Who may say what else a page is called: whoever may change its title. */
const mayEdit = {
  view: false,
  comment: false,
  edit: true,
  full: true,
} as const satisfies Record<AccessLevel, boolean>;

export interface OtherNamesProps {
  page: Pick<PageNode, "id" | "title" | "other_names" | "level">;
}

/**
 * What else a page is called, with a way to add a name and to take one away, for the page's menu.
 * Each change is sent by itself. The names on screen are the page's own, which the workspace's
 * connection keeps current: a name appears once the server has taken it.
 */
export function OtherNames({ page }: OtherNamesProps) {
  const { id } = useWorkspace();
  const [typed, setTyped] = useState("");
  const [refusal, setRefusal] = useState<string | null>(null);
  const change = useChange({
    send: (names: OtherName[]) =>
      request("PATCH /api/workspaces/{workspace_id}/pages/{page_id}", {
        path: { workspace_id: id, page_id: page.id },
        body: { edit: "set_other_names", names },
      }),
    notDone: () => `The other names of ${called(page)} were not changed.`,
    row: () => page.id,
    scope: `other-names:${page.id}`,
  });
  const names = page.other_names;
  const editable = mayEdit[page.level];

  const add = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = tidy(typed);
    const why = refusalOf(name, names, page.title);
    setRefusal(why);
    if (why !== null) return;
    change.mutate([...names, name]);
    setTyped("");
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
                  onRemove={() => change.mutate(names.filter((other) => other !== name))}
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
            label="Other names"
            hideLabel={false}
            description="Search finds the page by these too, such as “Vacation” for “Annual leave”."
            value={typed}
            onChange={(event) => {
              setTyped(event.target.value);
              setRefusal(null);
            }}
            error={refusal}
            className="min-w-0 flex-1"
          />
          <Button type="submit" variant="soft" loading={change.isPending}>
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
