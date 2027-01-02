import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import { parseId } from "@/api/boundary";
import type {
  AiConnection,
  MeaningFit,
  MeaningFound,
  MeaningTrial,
  MeaningTrialInput,
} from "@/api/types";
import { Confirm, problemIn, Section } from "@/features/settings";
import {
  Button,
  Callout,
  FormError,
  Select,
  Spinner,
  TextArea,
  TextField,
  VisuallyHidden,
} from "@/ui";

import { foundModels } from "./model-form";
import {
  comparedWords,
  durationWords,
  failsInOthers,
  foundWords,
  numbersOf,
  readNumbers,
  saidBy,
  triedWords,
  unfitWords,
} from "./meaning-words";
import { useChooseModel, useTryModel } from "./use-meaning";
import { hostOf, whose } from "./words";

const fields = { connection_id: "connection", model: "model", numbers: "numbers" } as const;

interface Entered {
  connection: string;
  model: string;
  numbers: string;
  question: string;
  page: string;
}

/** What was entered, as the server takes it. What is empty is left to the server. */
function inputOf(entered: Entered): MeaningTrialInput | null {
  const connection = parseId("AiConnectionId", entered.connection);
  const model = entered.model.trim();
  if (connection === null || model === "") return null;
  const numbers = readNumbers(entered.numbers);
  if (numbers === null) return null;
  return {
    connection_id: connection,
    model,
    ...(numbers === undefined ? {} : { numbers }),
    ...(entered.question === "" ? {} : { before_question: entered.question }),
    ...(entered.page === "" ? {} : { before_page: entered.page }),
  };
}

/** What only few models need, out of the way of everybody else. */
function More({
  entered,
  refused,
  set,
}: {
  entered: Entered;
  /** What the server says about the count of numbers. */
  refused: string | null | undefined;
  set: (changes: Partial<Entered>) => void;
}) {
  const isNone = readNumbers(entered.numbers) === null;
  return (
    <details className="group">
      <summary className="w-fit cursor-pointer rounded-xs text-sm font-medium text-accent-text">
        More
      </summary>
      <div className="mt-4 grid gap-5">
        <TextField
          label="How many numbers it gives for a text"
          value={entered.numbers}
          onValueChange={(numbers) => set({ numbers })}
          inputMode="numeric"
          autoComplete="off"
          description="Leave it empty: then it is as many as the model gives by itself. Few models can be asked for fewer. Fewer numbers take less room, and find a little less."
          error={isNone ? "Enter a whole number from 32 to 4,096, or nothing." : refused}
        />
        <TextArea
          label="In front of every question"
          value={entered.question}
          onValueChange={(question) => set({ question })}
          rows={2}
          maxLength={500}
          description="Some models want words in front of a text, and find nonsense without them. For the well-known ones the server knows them."
        />
        <TextArea
          label="In front of every piece of a page"
          value={entered.page}
          onValueChange={(page) => set({ page })}
          rows={2}
          maxLength={500}
        />
      </div>
    </details>
  );
}

/** Which model to try, over which connection. */
function TrialForm({
  connections,
  running,
}: {
  connections: readonly AiConnection[];
  running: boolean;
}) {
  const [entered, setEntered] = useState<Entered>({
    connection: connections[0]?.id ?? "",
    model: "",
    numbers: "",
    question: "",
    page: "",
  });
  const attempt = useTryModel();
  const problem = problemIn(attempt.error, { inputs: fields, unknown: attempt.lost });
  const input = inputOf(entered);
  const chosen = connections.find(({ id }) => id === entered.connection);
  const found = chosen === undefined ? [] : foundModels(chosen);
  const set = (changes: Partial<Entered>) => setEntered((now) => ({ ...now, ...changes }));
  return (
    <form
      noValidate
      className="grid max-w-[64ch] gap-5"
      onSubmit={(event) => {
        event.preventDefault();
        if (input !== null) attempt.mutate(input);
      }}
    >
      <Select
        label="Connection"
        value={entered.connection}
        onValueChange={(connection) => set({ connection })}
        options={connections.map(({ id, name }) => ({ value: id, label: name }))}
        description={chosen === undefined ? undefined : `At ${hostOf(chosen.destination)}.`}
        error={messageAt(problem, "connection")}
      />
      <TextField
        label="Model"
        value={entered.model}
        onValueChange={(model) => set({ model })}
        maxLength={200}
        autoComplete="off"
        autoCapitalize="none"
        spellCheck={false}
        list="meaning-models"
        description="As the provider calls it. It has to be a model for embeddings, such as embeddinggemma or bge-m3, and none that writes. With Ollama, get it first with “ollama pull”."
        error={messageAt(problem, "model")}
      />
      <datalist id="meaning-models">
        {found.map((name) => (
          <option key={name} value={name} />
        ))}
      </datalist>
      <More entered={entered} refused={messageAt(problem, "numbers")} set={set} />
      <FormError>{messageAt(problem, "form")}</FormError>
      <Button
        type="submit"
        className="justify-self-start"
        disabled={input === null || running}
        loading={attempt.isPending}
      >
        Try it
      </Button>
    </form>
  );
}

type FitTrial = Extract<MeaningTrial, { state: "fit" }>;

/** What is asked before the text of all pages goes somewhere. It is said in full, because nobody else is asked. */
function UseIt({ fit: { id, model }, onClose }: { fit: MeaningFit; onClose: () => void }) {
  const choose = useChooseModel();
  const host = hostOf(model.destination);
  return (
    <Confirm
      tone="default"
      title={`Send the text of the pages to ${host}?`}
      description={
        <span className="grid gap-2.5">
          <span>
            From now on the text of every page goes to {host}, in every workspace of this server. So
            does what people say about the pages in comments, and whatever anybody searches for.{" "}
            {whose(model.destination)}
          </span>
          <span>
            Nobody else is asked. Everybody can read in the settings of their workspace where the
            text goes. Spaces that are closed to the assistant stay out: there, search finds words
            only.
          </span>
          {model.destination.place === "outside" && (
            <span className="font-medium text-ink">
              What was sent stays with whoever runs it, also if you choose another model later.
            </span>
          )}
        </span>
      }
      confirmLabel="Send the text there"
      change={choose}
      input={{ reader: "tried", trial_id: id, origin: model.destination.origin }}
      onClose={onClose}
    />
  );
}

/** What was found with so many numbers. */
function Facts({ fit, ofThisServer }: { fit: MeaningFit; ofThisServer: MeaningFound }) {
  return (
    <ul className="grid list-disc gap-1.5 ps-5 text-sm text-pretty marker:text-ink-faint">
      {foundWords(fit.found, ofThisServer).map((words) => (
        <li key={words}>{words}</li>
      ))}
      <li>{comparedWords(fit)}</li>
      <li>To read the pages of this server takes it {durationWords(fit.minutes)}.</li>
    </ul>
  );
}

function Fit({ trial }: { trial: FitTrial }) {
  const [asking, setAsking] = useState<MeaningFit | null>(null);
  const { fit, fewer, built_in_found: ofThisServer } = trial;
  const tried = triedWords(fit);
  return (
    <div className="grid max-w-[64ch] gap-4">
      <h3 className="text-base font-semibold wrap-anywhere">{fit.model.model} can be used</h3>
      <Facts fit={fit} ofThisServer={ofThisServer} />
      {fewer !== null && (
        <>
          <h4 className="text-sm font-semibold">
            With {numbersOf(fewer)} numbers for a text, for which it can be asked as well
          </h4>
          <Facts fit={fewer} ofThisServer={ofThisServer} />
        </>
      )}
      {failsInOthers(fit.found) && (
        <Callout tone="warn" title="It hardly knows other languages than English">
          If people here write in another language, take another model.
        </Callout>
      )}
      {tried !== null && <Callout title="Nobody here knows this model">{tried}</Callout>}
      <div className="flex flex-wrap gap-2">
        {fewer !== null && (
          <Button variant="primary" onClick={() => setAsking(fewer)}>
            Use it with {numbersOf(fewer)} numbers…
          </Button>
        )}
        <Button variant={fewer === null ? "primary" : "outline"} onClick={() => setAsking(fit)}>
          {fewer === null ? "Use this model…" : `Use it with ${numbersOf(fit)} numbers…`}
        </Button>
      </div>
      {asking !== null && <UseIt fit={asking} onClose={() => setAsking(null)} />}
    </div>
  );
}

function Unfit({ trial }: { trial: Extract<MeaningTrial, { state: "unfit" }> }) {
  const said = trial.reason.why === "problem" ? saidBy(trial.reason.problem) : null;
  return (
    <Callout
      tone="danger"
      title={`${trial.model} cannot be used for this`}
      className="max-w-[64ch]"
    >
      <p className="mt-0.5">{unfitWords(trial.reason)}</p>
      {said !== null && (
        <p className="mt-1.5 wrap-anywhere text-ink-muted">The provider says: {said}</p>
      )}
    </Callout>
  );
}

function Result({ trial }: { trial: MeaningTrial }) {
  switch (trial.state) {
    case "never":
      return null;
    case "running":
      return (
        <p className="flex items-center gap-2.5 text-sm text-pretty text-ink-muted">
          <Spinner size="sm" label={null} />
          Trying {trial.model} with made-up pages and questions. A model on a machine of your own
          may have to be loaded first. This can take a few minutes, and you can leave the page.
        </p>
      );
    case "fit":
      return <Fit trial={trial} />;
    case "unfit":
      return <Unfit trial={trial} />;
  }
}

function announced(trial: MeaningTrial): string {
  switch (trial.state) {
    case "never":
      return "";
    case "running":
      return `${trial.model} is being tried.`;
    case "fit":
      return `${trial.fit.model.model} was tried, and can be used.`;
    case "unfit":
      return `${trial.model} was tried, and cannot be used.`;
  }
}

/** Trying another model, and what came of it. Nothing of any page is sent before somebody says yes. */
export function TrialSection({
  connections,
  trial,
}: {
  connections: readonly AiConnection[];
  trial: MeaningTrial;
}) {
  return (
    <Section
      title="Try another model"
      description="It gets made-up pages and questions, and nothing of yours. Afterwards you see what it found, and decide."
    >
      <TrialForm connections={connections} running={trial.state === "running"} />
      {/* Once, when it is another one. What is below can change with every look at the server. */}
      <VisuallyHidden>
        <span role="status">{announced(trial)}</span>
      </VisuallyHidden>
      <div className="mt-7 empty:hidden">
        <Result trial={trial} />
      </div>
    </Section>
  );
}
