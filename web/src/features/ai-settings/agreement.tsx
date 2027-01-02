import type { AiAgreement, AiStanding } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Failures, Section, When } from "@/features/settings";
import { Button } from "@/ui";

import { useAgreement } from "./use-assistant";
import { hostOf, whose } from "./words";

type On = Extract<AiStanding, { state: "on" }>;

function Given({ agreement }: { agreement: AiAgreement }) {
  return agreement.state === "given" ? (
    <p className="text-sm text-ink-muted">
      You agreed <When at={agreement.at} form="relative" />.
    </p>
  ) : null;
}

/** What is sent for the reader and where to, and whether they agree to it. */
export function Agreement({ standing }: { standing: On }) {
  const { name } = useWorkspace();
  const change = useAgreement();
  const { model, destination, agreement } = standing;
  const isGiven = agreement.state === "given";
  return (
    <Section title="Your agreement">
      <div className="grid max-w-[64ch] gap-4">
        <p className="text-base text-pretty">
          When you ask the assistant of {name} something, your question and the pages it reads for
          it go to <strong className="font-medium">{hostOf(destination)}</strong>, to the model{" "}
          {model}. {whose(destination)} Zettel does not send your name or your email address along.{" "}
          {isGiven ? "" : "Until you agree, nothing of yours goes there for that."}
        </p>
        <Given agreement={agreement} />
        <Failures of={change.failures} />
        <div>
          <Button
            variant={isGiven ? "outline" : "primary"}
            loading={change.isPending}
            onClick={() => change.mutate(isGiven ? null : destination)}
          >
            {isGiven ? "Take it back" : "I agree"}
          </Button>
        </div>
      </div>
    </Section>
  );
}
