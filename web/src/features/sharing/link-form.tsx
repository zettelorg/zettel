import { X } from "lucide-react";
import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import { limits } from "@/api/limits";
import type { PublicLinkSettings, PublicReach } from "@/api/types";
import { FormDialog, problemIn, type Refusals } from "@/features/settings";
import { useFormDraft } from "@/lib/form-draft";
import { IconButton, Select, Switch, TextField } from "@/ui";

import { dayOf, endOf, today } from "./end-day";

/** What a link shows, as its row says it after "Shows". */
export const reachNames: Record<PublicReach, string> = {
  page_and_below: "this page and the pages below it",
  page_below_and_values:
    "this page and the pages below it, with the columns and values of databases",
  page: "only this page",
};

const reachOrder = [
  "page_and_below",
  "page_below_and_values",
  "page",
] as const satisfies PublicReach[];

/** Which pages a link shows. Whether it shows the values of databases is a switch of its own, where it can show some. */
type Pages = Exclude<PublicReach, "page_below_and_values">;

const pagesOf = (shows: PublicReach): Pages => (shows === "page" ? "page" : "page_and_below");

const reaches: { value: Pages; label: string }[] = [
  { value: "page_and_below", label: "This page and the pages below it" },
  { value: "page", label: "Only this page" },
];

const reachMeans: Record<Pages, string> = {
  page_and_below: "Pages below it that are restricted are not shown.",
  page: "The pages below it are not shown.",
};

export interface LinkFormProps {
  /** What the form is of, by which it is kept while it is filled in: see `useFormDraft`. */
  about: string;
  title: string;
  description: string;
  /** The verb of what the form does: "Make link". */
  submitLabel: string;
  /** What the fields begin with. */
  settings: PublicLinkSettings;
  /** The request, as its change has it. */
  change: { isPending: boolean; error: Error | null };
  /** The screen's own words for the refusals of this change. */
  known: Refusals;
  /** What to say when no answer came: the whole sentence. */
  unknown: string;
  /** Sends the settings, and tells when the server has them: nothing of them is kept then. */
  onSubmit: (settings: PublicLinkSettings) => Promise<unknown>;
  onClose: () => void;
}

/**
 * What is decided about a public link: a name that tells it from the others, what it shows, and
 * the day on which it ends. Nothing is sent before the button is pressed, and no day that is over.
 */
export function LinkForm({
  about,
  title,
  description,
  submitLabel,
  settings,
  change,
  known,
  unknown,
  onSubmit,
  onClose,
}: LinkFormProps) {
  const form = useFormDraft(about, (kept) => ({
    name: kept.text("name", settings.name ?? ""),
    shows: kept.choice("shows", reachOrder, settings.shows),
    day: kept.text("day", settings.ends_at === null ? "" : dayOf(settings.ends_at)),
  }));
  const { name, shows, day } = form.fields;
  // A day that the form begins with was not typed just now: one that is over by now is said at once.
  const [left, setLeft] = useState(true);
  const first = today();
  // A day that was not changed stays the very moment that it was: whoever picked it may have been in
  // another time zone, and a new name must not make the link last longer.
  const ends_at =
    settings.ends_at !== null && day === dayOf(settings.ends_at) ? settings.ends_at : endOf(day);
  // A year is typed digit by digit, and is long over until the last one.
  const over = day !== "" && day < first;
  const problem = problemIn(
    change.error,
    { inputs: { name: "name", ends_at: "ends_at" }, unknown },
    known,
  );
  return (
    <FormDialog
      title={title}
      description={description}
      submitLabel={submitLabel}
      pending={change.isPending}
      ready={day === "" || (ends_at !== null && !over)}
      error={messageAt(problem, "form")}
      onSubmit={() => {
        const said = name.trim();
        form.storedBy(
          onSubmit({
            name: said === "" ? null : said,
            shows,
            ends_at: day === "" ? null : ends_at,
          }),
        );
      }}
      onClose={onClose}
      draft={form}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={(next) => form.change({ name: next })}
        maxLength={limits.public_link_name_chars}
        autoComplete="off"
        description="Tells this link from the others of the page: who it is for. Only people with full access to the page and the admins of the workspace see it, never a visitor."
        error={messageAt(problem, "name")}
      />
      <Select
        label="Shows"
        value={pagesOf(shows)}
        onValueChange={(next) => form.change({ shows: next })}
        options={reaches}
        description={reachMeans[pagesOf(shows)]}
      />
      {shows !== "page" && (
        <Switch
          label="Show columns and values"
          description="Every column and value of the databases that the link shows becomes public, also hidden columns and those added later."
          checked={shows === "page_below_and_values"}
          onCheckedChange={(on) =>
            form.change({ shows: on ? "page_below_and_values" : "page_and_below" })
          }
        />
      )}
      <TextField
        type="date"
        label="Ends on"
        min={first}
        value={day}
        onValueChange={(typed) => {
          form.change({ day: typed });
          setLeft(false);
        }}
        onBlur={() => setLeft(true)}
        description="Without a day, the link works until somebody ends it."
        error={
          over && left ? "A link cannot end on a day that is over." : messageAt(problem, "ends_at")
        }
        end={
          day !== "" && (
            <IconButton
              size="sm"
              variant="ghost"
              label="No end day"
              icon={X}
              onClick={() => form.change({ day: "" })}
            />
          )
        }
      />
    </FormDialog>
  );
}
