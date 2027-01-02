import { ArrowDownUp, ListFilter, Plus } from "lucide-react";
import { useState } from "react";

import { errorCode } from "@/api/errors";
import { limits } from "@/api/limits";
import type { OwnSetup } from "@/api/rows";
import type { ViewId } from "@/api/types";
import { sayCopy, saySetup } from "@/api/views";
import { Button, Icon, Popover, showToast } from "@/ui";

import { useShown } from "./context";
import { useNewRow } from "./use-new-row";
import { NameDialog } from "./dialogs";
import { Filters } from "./setup/filters";
import { Sorts } from "./setup/sorts";
import { wholeOf } from "./setup/tests";
import { ViewMenu } from "./setup/view-menu";
import { freeViewName } from "./view-tabs";

/** Whether the person has set anything for themselves. */
const isOwn = (own: OwnSetup) => Object.keys(own).length > 0;

/** What a tool is called, with how many there are. Where a row is open beside the table there is room for its sign and the number alone. */
const counted = (word: string, count: number) => (
  <>
    <span className="db-word">{word}</span>
    {count > 0 && ` (${count})`}
  </>
);

/**
 * What somebody has set for themselves is theirs alone until they save it: nobody else's screen changes because one person
 * looks for something.
 */
export function OwnBar({ onMade }: { onMade: (view: ViewId) => void }) {
  const { database, view, asked, own, setOwn, setup, editable } = useShown();
  const [naming, setNaming] = useState(false);
  const [isSaving, setSaving] = useState(false);
  if (!isOwn(own)) return null;
  const save = () => {
    setSaving(true);
    // A change of one's own that is still on its way makes it another version, and is none of somebody else.
    const isAlone = asked === view;
    void setup
      .changeView(view, (now) => saySetup(wholeOf(database, own), isAlone ? view : now), true)
      .then(
        // What was set meanwhile is not saved.
        () => setOwn((now) => (now === own ? {} : now)),
        (error: unknown) =>
          showToast({
            title:
              errorCode(error) === "value_changed"
                ? "Somebody has changed this view meanwhile"
                : "The view was not changed",
            description: "Yours is still set for you. Look at the view, and save it again.",
            tone: "danger",
          }),
      )
      .finally(() => setSaving(false));
  };
  return (
    <div className="db-own flex items-center gap-2 rounded-sm bg-sunken py-1 pr-1 pl-2.5 text-sm">
      <p className="mr-auto min-w-0 truncate text-ink-muted">Only you see the rows like this.</p>
      <Button size="sm" variant="ghost" onClick={() => setOwn({})}>
        Reset
      </Button>
      {editable && (
        <Button size="sm" variant="ghost" onClick={() => setNaming(true)}>
          Save as a new view…
        </Button>
      )}
      {/* Somebody who does not see all filters of a view would take the others away. */}
      {editable && !view.in_part && (
        <Button size="sm" loading={isSaving} onClick={save}>
          Save for everybody
        </Button>
      )}
      {naming && (
        <NameDialog
          title="Save as a new view"
          label="Name of the view"
          name={freeViewName(view.name, database)}
          max={limits.property_name_chars}
          submitLabel="Save"
          alwaysSaves
          onSave={async (name) => {
            const made = await setup.addView(
              () => sayCopy(name, wholeOf(database, view), wholeOf(database, own)),
              true,
            );
            if (made === null) return;
            setOwn({});
            onMade(made.id);
          }}
          onClose={() => setNaming(false)}
        />
      )}
    </div>
  );
}

export interface ToolbarProps {
  filtering: boolean;
  setFiltering: (open: boolean) => void;
}

/** The filters, the order and everything else about a view, and a new row. */
export function Toolbar({ filtering, setFiltering }: ToolbarProps) {
  const { view, own, setOwn, editable } = useShown();
  const add = useNewRow();
  const tests = own.filters ?? view.filters;
  const sorts = own.sorts ?? view.sorts;
  const change = (part: OwnSetup) => setOwn({ ...own, ...part });
  return (
    <div className="db-tools flex items-center gap-1">
      <Popover
        open={filtering}
        onOpenChange={setFiltering}
        align="end"
        title="Filters"
        className="db-panel"
        trigger={
          <Button variant="ghost" title="Filter" iconStart={<Icon icon={ListFilter} />}>
            {counted("Filter", tests.length)}
          </Button>
        }
      >
        <Filters
          tests={tests}
          fits={own.fits ?? view.fits}
          others={(own.filter_groups ?? view.filter_groups).length}
          onChange={change}
        />
      </Popover>
      <Popover
        align="end"
        title="Order of the rows"
        className="db-panel"
        trigger={
          <Button variant="ghost" title="Sort" iconStart={<Icon icon={ArrowDownUp} />}>
            {counted("Sort", sorts.length)}
          </Button>
        }
      >
        <Sorts sorts={sorts} onChange={change} />
      </Popover>
      <ViewMenu />
      {editable && (
        <Button
          variant="primary"
          title="New row"
          className="ml-1"
          iconStart={<Icon icon={Plus} />}
          onClick={add}
        >
          <span className="db-word">New row</span>
        </Button>
      )}
    </div>
  );
}
