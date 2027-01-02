import { Link } from "@tanstack/react-router";
import { useRef, useState, type RefObject } from "react";

import type { MeaningModel, MeaningOverview, MeaningTrouble } from "@/api/types";
import { AdminFrame } from "@/features/admin";
import { Confirm, LoadFailure, Section, SettingsPage, When } from "@/features/settings";
import { Button, Callout, Skeleton, VisuallyHidden } from "@/ui";

import { TrialSection } from "./meaning-trial";
import { problemWords, saidBy } from "./meaning-words";
import { useConnections } from "./use-connections";
import { useChooseModel, useMeaningOverview } from "./use-meaning";
import { hostOf, whose } from "./words";

function readingWords({ reading, model, others_allowed: others }: MeaningOverview): string {
  switch (reading.state) {
    case "off":
      return "Search by meaning is turned off on this server, because ZETTEL_MEANING is off. Search finds words only.";
    case "no_model":
      return `There is no model on this server, or too little memory for it: its log says which. Search finds words only${others ? ", until you choose a model below" : ""}.`;
    case "beginning":
      return "The model is being opened.";
    case "reading":
      return `${reading.percent}% of the pages are read. ${
        reading.one_before_answers
          ? "In a workspace that is not done, the model before it still answers, and knows the pages as they were."
          : "Until all are read, search may miss pages that say the same in other words."
      }`;
    case "ready":
      return model === null
        ? "It has read all pages."
        : "It has read all pages of the spaces that are open to the assistant.";
  }
}

function Trouble({
  trouble,
  reading,
}: {
  trouble: MeaningTrouble;
  reading: MeaningOverview["reading"];
}) {
  const said = saidBy(trouble.problem);
  const isFormerThere = reading.state === "reading" && reading.one_before_answers;
  return (
    <Callout tone="danger" title="It does not answer" className="mt-4 max-w-[64ch]">
      <p className="mt-0.5">{problemWords(trouble.problem)}</p>
      {said !== null && (
        <p className="mt-1.5 wrap-anywhere text-ink-muted">The provider says: {said}</p>
      )}
      <p className="mt-1.5 text-ink-muted">
        It was asked <When at={trouble.at} form="relative" />, and is asked again by itself.{" "}
        {isFormerThere
          ? "Meanwhile search finds words only in a workspace that it has read, and the model before it answers in the others. No page is lost."
          : "Search finds words meanwhile, and no page is lost."}
      </p>
    </Callout>
  );
}

/** What is announced: another state, and never another percentage. */
function announced({ reading }: MeaningOverview): string {
  switch (reading.state) {
    case "off":
    case "no_model":
      return "No model reads the pages.";
    case "beginning":
      return "The model is being opened.";
    case "reading":
      return "The model is reading the pages.";
    case "ready":
      return "The model has read all pages.";
  }
}

/** Where the text goes with a model of somebody else. */
function Theirs({ model }: { model: MeaningModel }) {
  return (
    <>
      <p className="mt-1.5 max-w-[64ch] text-sm text-pretty">
        The text of every page in a space that is open to the assistant goes to{" "}
        <strong className="font-semibold wrap-anywhere">{hostOf(model.destination)}</strong>. So
        does what people say about these pages in comments, and whatever anybody searches for.{" "}
        {whose(model.destination)}
      </p>
      {model.english_alone && (
        <p className="mt-1.5 max-w-[64ch] text-sm text-pretty">
          It hardly knows other languages than English.
        </p>
      )}
    </>
  );
}

/** The way back. The button that opens the question goes with the model, so the focus goes to `home` then. */
function Back({
  host,
  home,
  onClose,
}: {
  host: string;
  home: RefObject<HTMLElement | null>;
  onClose: () => void;
}) {
  const isBack = useRef(false);
  const choose = useChooseModel(() => {
    isBack.current = true;
  });
  return (
    <Confirm
      tone="default"
      title="Use the model of this server again?"
      description={`Nothing goes to ${host} any more, from this moment on. What was sent stays there. The model of this server reads all pages anew, and until it is done search may miss pages that say the same in other words.`}
      confirmLabel="Use the model of this server"
      change={choose}
      input={{ reader: "built_in" }}
      onClose={onClose}
      finalFocus={() => (isBack.current ? home.current : true)}
    />
  );
}

function Now({ overview }: { overview: MeaningOverview }) {
  const { model, reading, trouble } = overview;
  const isOn = reading.state !== "off" && (model !== null || reading.state !== "no_model");
  const [leaving, setLeaving] = useState<string | null>(null);
  const name = useRef<HTMLParagraphElement>(null);
  return (
    <Section title="Which model reads the pages">
      <VisuallyHidden>
        <span role="status">{announced(overview)}</span>
      </VisuallyHidden>
      {isOn && (
        <p ref={name} tabIndex={-1} className="text-base font-medium wrap-anywhere">
          {model === null
            ? "The model of this server"
            : `${model.model}, over ${model.connection_name}`}
        </p>
      )}
      <p className="mt-1 max-w-[64ch] text-sm text-pretty text-ink-muted">
        {readingWords(overview)}
      </p>
      {isOn && model === null && (
        <p className="mt-1.5 max-w-[64ch] text-sm text-pretty">
          Nothing leaves this server for it. It knows a hundred languages.
        </p>
      )}
      {trouble !== null && <Trouble trouble={trouble} reading={reading} />}
      {isOn && model !== null && (
        <>
          <Theirs model={model} />
          <Button className="mt-4" onClick={() => setLeaving(hostOf(model.destination))}>
            Use the model of this server…
          </Button>
        </>
      )}
      {leaving !== null && <Back host={leaving} home={name} onClose={() => setLeaving(null)} />}
    </Section>
  );
}

function Another({ overview }: { overview: MeaningOverview }) {
  const connections = useConnections();
  if (overview.reading.state === "off") return null;
  if (!overview.others_allowed) {
    return (
      <Section title="Try another model">
        <p className="max-w-[64ch] text-sm text-pretty text-ink-muted">
          AI is turned off on this server (<code className="font-mono text-xs">ZETTEL_AI</code>), so
          the pages go to no other model.
        </p>
      </Section>
    );
  }
  if (connections.data === undefined) {
    return connections.error === null ? null : (
      <LoadFailure
        what="the connections"
        error={connections.error}
        onRetry={() => void connections.refetch()}
        retrying={connections.isRefetching}
      />
    );
  }
  const usable = connections.data.connections.filter(({ provider }) => provider === "compatible");
  if (usable.length === 0) {
    return (
      <Section title="Try another model">
        <p className="max-w-[64ch] text-sm text-pretty text-ink-muted">
          A model of your own, such as one with Ollama, is asked over a connection. Add one under{" "}
          <Link
            to="/admin/assistant"
            className="rounded-xs font-medium text-accent-text underline underline-offset-[3px]"
          >
            Assistant
          </Link>{" "}
          first, of the kind that speaks like OpenAI. No workspace has to use it for the assistant.
        </p>
      </Section>
    );
  }
  return <TrialSection connections={usable} trial={overview.trial} />;
}

function Page() {
  const overview = useMeaningOverview();
  return (
    <SettingsPage
      title="Search by meaning"
      description="Search also finds pages that say the same in other words. For that a model reads every page once, and again when it is changed. One comes with this server. You can have another one read them."
    >
      {overview.data !== undefined && (
        <>
          <Now overview={overview.data} />
          <Another overview={overview.data} />
        </>
      )}
      {overview.data === undefined && overview.error === null && (
        <div role="status" aria-label="Loading the model" aria-busy="true">
          <Skeleton className="w-56" />
          <Skeleton className="mt-3 w-72" />
        </div>
      )}
      {overview.data === undefined && overview.error !== null && (
        <LoadFailure
          what="the model"
          error={overview.error}
          onRetry={() => void overview.refetch()}
          retrying={overview.isRefetching}
        />
      )}
    </SettingsPage>
  );
}

/** Which model reads the pages for search by meaning, for the server's admins. */
export function MeaningAdminPage() {
  return (
    <AdminFrame>
      <Page />
    </AdminFrame>
  );
}
