import { useRef, useState, type ReactNode } from "react";

import { useWorkspace } from "@/app/session";
import { Button, Callout, Select } from "@/ui";

import { focusStill } from "@/lib/focus";
import { address, bearerValue, header, viaZtl, type Target } from "./connect-lines";
import {
  aboutTokenIn,
  Copyable,
  Outside,
  Remark,
  Step,
  Steps,
  tokenFrom,
  Way,
  WayHeadingLevel,
  type Connecting,
  type WayHeading,
} from "./connect-parts";
import { ClaudeCode, ClaudeDesktop, Codex } from "./connect-programs";
import { inOrder, ZtlWay } from "./connect-ztl";
import { namesOf } from "./profile-name";
import { reachOf, type Unreachable } from "./server-address";

/** What a person may want to connect. Each has steps of its own, and nobody sees the others'. */
export type Program = "claude_code" | "claude_desktop" | "claude_ai" | "codex" | "other";

const programs = [
  "claude_code",
  "claude_desktop",
  "claude_ai",
  "codex",
  "other",
] as const satisfies Program[];

const programNames: Record<Program, string> = {
  claude_code: "Claude Code",
  claude_desktop: "Claude Desktop",
  claude_ai: "claude.ai",
  codex: "Codex",
  other: "Another program or service",
};

/** Why a service on the internet cannot get to this server, after "cannot reach it: ". */
const unreachable: Record<Unreachable, string> = {
  no_https: "its address has no HTTPS.",
  private_name: "its address means something only inside your own network.",
  other_port: "they only connect to the usual port of HTTPS, 443.",
};

interface ClaudeAiProps extends Connecting {
  /** Shows the steps of a program that runs on this computer instead. */
  onChoose: (program: Program) => void;
}

/**
 * claude.ai connects from Anthropic's computers, so it needs a server that the internet reaches.
 * Its dialog has more than one form. Where it offers "API key", it takes the token alone and adds
 * "Authorization: Bearer" itself. Where it does not, the header is entered by name and value, and
 * the value is sent as it is.
 */
function ClaudeAi({ target, token, onChoose }: ClaudeAiProps) {
  const reach = reachOf(target.origin);
  if (reach.from === "here") {
    return (
      <Callout
        tone="warn"
        action={
          <Button size="sm" onClick={() => onChoose("claude_code")}>
            Show Claude Code instead
          </Button>
        }
      >
        claude.ai connects from Anthropic's computers, not from yours. They cannot reach{" "}
        {target.origin}: {unreachable[reach.why]} Claude Code and Claude Desktop run on your
        computer, and can.
      </Callout>
    );
  }
  return (
    <Steps>
      <Step title="On claude.ai, open the connectors, press “Add”, and then “Add custom connector”.">
        <Remark>
          <Outside to="https://claude.ai/customize/connectors">
            Open the connectors of claude.ai
          </Outside>
          . It connects from Anthropic's computers, so this server has to be reachable from the
          internet.
        </Remark>
      </Step>
      <Step title="Paste this as the address of the server, and press “Continue”.">
        <Copyable line={address(target.origin, "all")} hideLabel />
      </Step>
      <Step title="Say how it signs in: with the token, in one of two ways.">
        <Remark>
          <strong className="font-medium text-ink">If the dialog offers “API key”:</strong> choose
          it, and paste the token alone, {tokenFrom(token)}, with nothing before it. Under “Send
          as”, choose “Authorization: Bearer”: claude.ai writes those words itself.
        </Remark>
        <Remark>
          <strong className="font-medium text-ink">If it offers no “API key”:</strong> choose “No
          sign-in”, open “Request headers” (under “Advanced” if you do not see it), choose the name
          “authorization”, and paste this as its value. Here the word Bearer is part of it.
        </Remark>
        <Copyable line={bearerValue(token)} description={aboutTokenIn(token)} />
        <Remark>
          The dialog has more than one form. If yours looks different again, what counts is that
          claude.ai sends the header Authorization with the value Bearer, a space, and the token.
        </Remark>
      </Step>
      <Step title="Press “Add”, and then “Connect” if the connector shows it.">
        <Remark>
          These settings cannot be changed afterwards: to correct one, remove the connector and add
          it again.{" "}
          <Outside to="https://claude.com/docs/connectors/custom/remote-mcp">
            What Anthropic says about custom connectors
          </Outside>
          .
        </Remark>
      </Step>
    </Steps>
  );
}

/** Whatever else speaks MCP: with the address and a header, or by starting `ztl`. */
function Other({ target, token }: Connecting) {
  const reach = reachOf(target.origin);
  const plain = (
    <Way
      key="plain"
      title="With an address and a header"
      about="For a program or a service that asks for the address of an MCP server. One that can only sign in with OAuth, such as ChatGPT, cannot connect."
    >
      {reach.from === "here" && (
        <Callout>
          A service on the internet cannot reach {target.origin}: {unreachable[reach.why]} A program
          on your computer or in your network can.
        </Callout>
      )}
      <Copyable line={address(target.origin, "core")} />
      <Copyable
        line={header(token)}
        description={`${aboutTokenIn(token)} Whatever you give it to keeps the token, so look where that is.`}
      />
    </Way>
  );
  const withZtl = (
    <ZtlWay
      key="ztl"
      title="With ztl, for a program that starts another one"
      target={target}
      token={token}
    >
      <Step title="Tell the program to start ztl.">
        <Copyable
          line={viaZtl.other(target.names)}
          hideLabel
          description="Most programs read this from a settings file with “mcpServers” in it. What they need is the command ztl, with these arguments."
        />
      </Step>
    </ZtlWay>
  );
  return <>{inOrder(plain, withZtl)}</>;
}

const steps: Record<Program, (props: ClaudeAiProps) => ReactNode> = {
  claude_code: ClaudeCode,
  claude_desktop: ClaudeDesktop,
  claude_ai: ClaudeAi,
  codex: Codex,
  other: Other,
};

export interface ConnectGuideProps {
  /** The token, while its dialog shows it, or `null` when the lines are looked up again later. */
  token: string | null;
  /** The token that is connected: its name and its end make the names it is connected under. */
  of: { name: string; last_four: string };
  /** The level of the headings in it: one below the heading that it stands under. */
  headings: WayHeading;
}

/**
 * How to connect a program or an AI assistant with a token. It asks which program first, and
 * shows the steps of that one alone, as lines to copy. Each token is connected under names of its
 * own, so a second program never takes over the token of the first.
 */
export function ConnectGuide({ token, of, headings }: ConnectGuideProps) {
  const { slug } = useWorkspace();
  const [program, setProgram] = useState<Program | null>(null);
  const chooser = useRef<HTMLButtonElement>(null);
  const target: Target = { origin: window.location.origin, workspace: slug, names: namesOf(of) };
  const Chosen = program === null ? null : steps[program];
  return (
    <div className="flex flex-col gap-5">
      <Select<Program>
        ref={chooser}
        label="Which program do you want to connect?"
        placeholder="Choose a program"
        value={program}
        onValueChange={setProgram}
        options={programs.map((value) => ({ value, label: programNames[value] }))}
        description={
          program === null
            ? "Its steps are shown once you have chosen. Each token is for one program."
            : undefined
        }
      />
      {Chosen !== null && (
        <WayHeadingLevel value={headings}>
          <Chosen
            target={target}
            token={token}
            onChoose={(other) => {
              setProgram(other);
              // What was pressed is gone with the steps it was in.
              focusStill(chooser.current);
            }}
          />
        </WayHeadingLevel>
      )}
    </div>
  );
}
