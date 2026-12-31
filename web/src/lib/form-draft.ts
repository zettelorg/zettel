import { useRef, useState } from "react";

import { dropDraft, keepDraft, keptDraft, partOf, type DraftName } from "./drafts";

/** What a form begins with: each field as it was typed last, or as it is without a draft. */
export interface KeptFields {
  text: (field: string, otherwise: string) => string;
  /** Something that was chosen, if it is still among what there is to choose. */
  choice: <Choice extends string>(
    field: string,
    choices: readonly Choice[],
    otherwise: NoInfer<Choice>,
  ) => Choice;
}

/** What is kept of a field: what was typed, and what stood there when the form was opened for it. */
interface KeptField {
  value: string;
  over: string;
}

function keptField(kept: unknown, field: string): KeptField | null {
  const entry = partOf(kept, field);
  const [value, over] = [partOf(entry, "value"), partOf(entry, "over")];
  return typeof value === "string" && typeof over === "string" ? { value, over } : null;
}

const fieldsIn = (kept: unknown): KeptFields => ({
  text: (field, otherwise) => keptField(kept, field)?.value ?? otherwise,
  choice: (field, choices, otherwise) => {
    const value = keptField(kept, field)?.value;
    return choices.find((choice) => choice === value) ?? otherwise;
  },
});

/**
 * Whether what was typed before still stands beside the same things. `changed`: a field that it was
 * typed into has got another value since, by somebody else or in another place.
 */
export type Since = "as_it_was" | "changed";

/** What the frame of a form needs of its draft. */
export interface GivenUp {
  /** The person gave the form up: what they typed is kept no longer. */
  forget: () => void;
  /** For a form to say (`TypedBefore`). Whoever types on has seen it. */
  since: Since;
  /** How many of the requests that the fields were sent with have ended, stored or not. */
  ended: number;
}

export interface FormDraft<Fields> extends GivenUp {
  fields: Fields;
  /** Changes some of the fields, and keeps what was changed in this browser. */
  change: (changes: Partial<Fields>) => void;
  /** The same by what the fields are at that moment, for whatever comes later than it was drawn. */
  changeFrom: (changes: (now: Fields) => Partial<Fields>) => void;
  /**
   * The fields are on their way to the server. Once that has them they are kept no longer, whether
   * or not the form is still there by then. What was typed after they were sent stays kept.
   *
   * Give it the promise of the change itself, as `mutateAsync` has it: the callbacks of `mutate` are
   * those of the form, and never run once that is gone.
   */
  storedBy: (request: Promise<unknown>) => void;
}

/** Only text, and choices, which are text too. A `SecretText` is neither. */
type TextFields<Fields> = { [Field in keyof Fields]: string };

/** The fields that are not as the form began, each with what it began with. */
function changedOf(begun: object, fields: object): Record<string, KeptField> {
  const changed = Object.entries(fields).flatMap(([field, value]: [string, unknown]) => {
    const over = partOf(begun, field);
    const isText = typeof value === "string" && typeof over === "string";
    return isText && value !== over ? [[field, { value, over }] as const] : [];
  });
  return Object.fromEntries(changed);
}

/** Whether a field that is still another one than now was typed over something else than now. */
function sinceOf(kept: unknown, begun: object, fields: object): Since {
  const isOld = Object.keys(changedOf(begun, fields)).some((field) => {
    const was = keptField(kept, field);
    return was !== null && was.over !== partOf(begun, field);
  });
  return isOld ? "changed" : "as_it_was";
}

const rawOf = (name: DraftName): string => JSON.stringify(keptDraft(name));

/** Keeps what is not as the form began, or nothing. Gives what is kept then, to know it again. */
function write(name: DraftName, begun: object, fields: object): string {
  const changed = changedOf(begun, fields);
  if (Object.keys(changed).length === 0) dropDraft(name);
  else keepDraft(name, { fields: changed });
  return rawOf(name);
}

/** The fields as the server has them once it has stored them: no name keeps the space around it. */
const asStored = (fields: object): object =>
  Object.fromEntries(
    Object.entries(fields).map(([field, value]: [string, unknown]) => [
      field,
      typeof value === "string" ? value.trim() : value,
    ]),
  );

const nameOf = (about: string) => `form-draft:${about}` as const;

/** Changes what is kept of a form that is not on the screen, by what is kept of it now. */
export function changeKeptForm<Fields extends TextFields<Fields>>(
  about: string,
  begin: (kept: KeptFields) => Fields,
  changes: (now: Fields) => Partial<Fields>,
): void {
  const now = begin(fieldsIn(partOf(keptDraft(nameOf(about)), "fields")));
  write(nameOf(about), begin(fieldsIn(null)), { ...now, ...changes(now) });
}

/**
 * The fields of a form that somebody types in, kept (`lib/drafts.ts`) until the server has them:
 * after a reload, or when its dialog was closed by a press beside it, they are there again.
 * `about` says which form it is, and of what: "new-space:<workspace>".
 *
 *     const draft = useFormDraft(`new-space:${workspace.id}`, (kept) => ({
 *       name: kept.text("name", ""),
 *       opening: kept.choice("opening", order, "invited"),
 *     }));
 *
 * Only what was changed is kept, with what it was changed from. Every other field is as the server
 * has it when the form is opened again: a form sends all its fields, and an old one that nobody
 * touched would undo what somebody else has done since.
 */
export function useFormDraft<Fields extends TextFields<Fields>>(
  about: string,
  begin: (kept: KeptFields) => Fields,
): FormDraft<Fields> {
  const name = nameOf(about);
  const [start] = useState(() => {
    const kept = partOf(keptDraft(name), "fields");
    const [begun, first] = [begin(fieldsIn(null)), begin(fieldsIn(kept))];
    return { begun, first, since: sinceOf(kept, begun, first) };
  });
  const [fields, setFields] = useState(start.first);
  const [since, setSince] = useState(start.since);
  const [ended, setEnded] = useState(0);
  // Two fields can change before the form is drawn again.
  const latest = useRef(fields);
  // What the server had when the form was opened, or was sent by it since.
  const begun = useRef<object>(start.begun);
  // What this form has written down last. The same form may be open once more, and write as well.
  const written = useRef<string | null>(null);
  const change = (changes: Partial<Fields>) => {
    const next = { ...latest.current, ...changes };
    latest.current = next;
    written.current = write(name, begun.current, next);
    setFields(next);
    setSince("as_it_was");
  };
  return {
    fields,
    since,
    ended,
    change,
    changeFrom: (changes) => change(changes(latest.current)),
    forget: () => dropDraft(name),
    storedBy: (request) => {
      const [sent, fieldsSent] = [rawOf(name), latest.current];
      const stored = request.then(
        () => {
          begun.current = asStored(fieldsSent);
          if (rawOf(name) === sent) dropDraft(name);
          // Typed since: it stands over what was just stored, and no longer over what was there before.
          else if (rawOf(name) === written.current)
            written.current = write(name, begun.current, latest.current);
        },
        // Whoever sent it says why it failed. The fields stay kept.
        () => undefined,
      );
      void stored.then(() => setEnded((count) => count + 1));
    },
  };
}
