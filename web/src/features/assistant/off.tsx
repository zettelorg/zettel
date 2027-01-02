import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";

import type { AiOff, AiStanding } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { hostOf, useAgreement, whose } from "@/features/ai-settings";
import { Button, FormError } from "@/ui";

import { refusalWords } from "./words";

interface SaysProps {
  title: string;
  children: ReactNode;
}

function Says({ title, children }: SaysProps) {
  return (
    <div className="as-says text-pretty text-ink-muted">
      <h3 className="text-base font-semibold text-ink">{title}</h3>
      {children}
    </div>
  );
}

const way = "text-accent-text hover:underline";

/** There is no assistant here, why, and for whoever can change that the way to where it is done. */
export function Off({ why }: { why: AiOff }) {
  const me = useMe();
  const { name, slug, role } = useWorkspace();
  switch (why) {
    case "on_server":
      return (
        <Says title="The assistant is turned off">
          <p>The admin of this server has turned every AI feature off.</p>
        </Says>
      );
    case "not_offered":
      return (
        <Says title="No language model is connected">
          <p>
            The assistant answers questions from your pages. For that it needs a language model: one
            that you pay for, or one on a machine of your own.
          </p>
          {me.instance_role === "admin" ? (
            <Link to="/admin/assistant" className={way}>
              Connect one for {name}
            </Link>
          ) : (
            <p>Only an admin of this server can connect one. Ask them to do it for {name}.</p>
          )}
        </Says>
      );
    case "not_chosen":
      return (
        <Says title="The assistant is not switched on yet">
          <p>
            It answers questions from your pages. Until it is on, nothing is sent for that. Whether
            a model reads the pages for search, and where, is in the settings under General.
          </p>
          {role === "admin" || role === "owner" ? (
            <Link to="/w/$slug/settings/assistant" params={{ slug }} className={way}>
              Switch it on for {name}
            </Link>
          ) : (
            <p>An admin or an owner of {name} can switch it on.</p>
          )}
        </Says>
      );
  }
}

type On = Extract<AiStanding, { state: "on" }>;

/** What is sent and where, before anything of the reader is. */
export function Agree({ standing }: { standing: On }) {
  const agree = useAgreement();
  const { destination, model } = standing;
  return (
    <Says title="Before you ask">
      <p>
        Your question, and the pages that are read for it, go to{" "}
        <strong className="font-medium text-ink">{hostOf(destination)}</strong>, to the model{" "}
        {model}. {whose(destination)}
      </p>
      <p>
        It reads what you can open yourself, in spaces that are open to the assistant. Nothing is
        sent for that before you ask, and your name and email address never are.
      </p>
      {agree.error !== null && <FormError>{refusalWords(agree.error)}</FormError>}
      <Button
        variant="primary"
        className="mt-1"
        loading={agree.isPending}
        onClick={() => agree.mutate(destination)}
      >
        I agree
      </Button>
    </Says>
  );
}
