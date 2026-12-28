import type { AiCheck, AiFailure, AiLongText, AiModelCheck, AiModelList } from "@/api/types";
import { When } from "@/features/settings";
import { Callout, Spinner } from "@/ui";

import { troubles } from "./words";

function Failed({ title, failure }: { title: string; failure: AiFailure }) {
  return (
    <Callout tone="danger" title={title}>
      <p className="mt-0.5">{troubles[failure.why]}</p>
      {failure.said !== null && (
        <p className="mt-1.5 wrap-anywhere text-ink-muted">The provider says: {failure.said}</p>
      )}
    </Callout>
  );
}

function Listed({ list }: { list: AiModelList }) {
  switch (list.result) {
    case "listed":
      return (
        <p>
          It answers, and has{" "}
          {list.models.length === 1 ? "one model" : `${list.models.length} models`}.
        </p>
      );
    case "failed":
      return <Failed title="It did not say which models it has" failure={list.failure} />;
  }
}

/** Only what somebody has to do something about. */
const longTexts: Record<AiLongText, string | null> = {
  kept: null,
  not_tried: null,
  forgotten:
    "Of a text of some 6,000 tokens the beginning was gone, and the program did not say so. With Ollama, set OLLAMA_CONTEXT_LENGTH=32768 and start it again.",
};

function Tried({ model: { model, result } }: { model: AiModelCheck }) {
  if (result.result === "failed") {
    return <Failed title={`${model} did not answer`} failure={result.failure} />;
  }
  const forgot = longTexts[result.long_text];
  return (
    <>
      <p className="wrap-anywhere">
        {model} answers, and{" "}
        {result.tools === "yes" ? "can look things up." : "cannot look things up."}
      </p>
      {result.tools !== "yes" && (
        <Callout tone="warn" title={`${model} did not use a tool when it was asked to`}>
          Without that a model cannot look anything up in the notes. Choose another one.
        </Callout>
      )}
      {forgot !== null && (
        <Callout tone="warn" title={`${model} forgets the beginning of a long text`}>
          {forgot}
        </Callout>
      )}
    </>
  );
}

/** What came of the last check, or that one is running. */
export function CheckResult({ check }: { check: AiCheck }) {
  return (
    <div role="status" className="grid gap-3 text-sm text-pretty empty:hidden">
      {check.state === "running" && (
        <p className="flex items-center gap-2.5 text-ink-muted">
          <Spinner size="sm" label={null} />
          Asking the provider. A model on a machine of your own may have to be loaded first.
        </p>
      )}
      {check.state === "done" && (
        <>
          <Listed list={check.list} />
          {check.model !== null && <Tried model={check.model} />}
          <p className="text-xs text-ink-muted">
            Checked <When at={check.at} form="relative" />
          </p>
        </>
      )}
    </div>
  );
}
