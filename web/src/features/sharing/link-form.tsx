import { X } from "lucide-react";
import { useState } from "react";

import { REMAKE } from "@/api/errors";
import { messageAt } from "@/api/form-problem";
import { limits } from "@/api/limits";
import type { PublicLinkSettings, PublicReach } from "@/api/types";
import { FormDialog, problemIn, type Refusals } from "@/features/settings";
import { IconButton, Select, TextField } from "@/ui";

import { dayOf, endOf, today } from "./end-day";

/** What a link shows, as its row says it after "Shows". */
export const reachNames: Record<PublicReach, string> = {
  page_and_below: "this page and the pages below it",
  page: "only this page",
};

const reaches: { value: PublicReach; label: string }[] = [
  { value: "page_and_below", label: "This page and the pages below it" },
  { value: "page", label: "Only this page" },
];

const reachMeans: Record<PublicReach, string> = {
  page_and_below: "Pages below it that are restricted are not shown.",
  page: "The pages below it are not shown.",
};

export interface LinkFormProps {
  title: string;
  description: string;
  /** The verb of what the form does: "Make link". */
  submitLabel: string;
  /** What the fields begin with. */
  settings: PublicLinkSettings;
  /** The request, as its change has it. */
  change: { isPending: boolean; error: Error | null; remakes?: boolean };
  /** The screen's own words for the refusals of this change. */
  known: Refusals;
  /** What to say when no answer came: the whole sentence. */
  unknown: string;
  onSubmit: (settings: PublicLinkSettings) => void;
  onClose: () => void;
}

/**
 * What is decided about a public link: a name that tells it from the others, what it shows, and
 * the day on which it ends. Nothing is sent before the button is pressed, and no day that is over.
 */
export function LinkForm({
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
  const [name, setName] = useState<string>(settings.name ?? "");
  const [shows, setShows] = useState(settings.shows);
  const [day, setDay] = useState(settings.ends_at === null ? "" : dayOf(settings.ends_at));
  const [left, setLeft] = useState(false);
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
      submitLabel={change.remakes === true ? REMAKE : submitLabel}
      pending={change.isPending}
      ready={day === "" || (ends_at !== null && !over)}
      error={messageAt(problem, "form")}
      onSubmit={() => {
        const said = name.trim();
        onSubmit({ name: said === "" ? null : said, shows, ends_at: day === "" ? null : ends_at });
      }}
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={setName}
        maxLength={limits.public_link_name_chars}
        autoComplete="off"
        description="Tells this link from the others of the page: who it is for. Only people with full access to the page and the admins of the workspace see it, never a visitor."
        error={messageAt(problem, "name")}
      />
      <Select
        label="Shows"
        value={shows}
        onValueChange={setShows}
        options={reaches}
        description={reachMeans[shows]}
      />
      <TextField
        type="date"
        label="Ends on"
        min={first}
        value={day}
        onValueChange={(typed) => {
          setDay(typed);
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
              onClick={() => setDay("")}
            />
          )
        }
      />
    </FormDialog>
  );
}
