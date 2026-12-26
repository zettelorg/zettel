import { useId, useState, type ReactNode } from "react";

import { useWorkspace } from "@/app/session";
import { Button, Callout, CopyField, Tab, TabList, TabPanel, Tabs } from "@/ui";

import {
  installLine,
  localLines,
  localOrder,
  loginLine,
  MASK,
  remoteLines,
  type Line,
} from "./connect-lines";
import { forZtl, reachOf, type Unreachable } from "./server-address";

/** The two ways to connect a program. The first works for every server, so it comes first. */
type Way = "here" | "internet";
const ways = ["here", "internet"] as const satisfies Way[];

const wayNames: Record<Way, string> = {
  here: "A program on this computer",
  internet: "A service on the internet",
};

/** Why a service on the internet cannot get to this server, after "They cannot reach it: ". */
const unreachable: Record<Unreachable, string> = {
  no_https: "its address has no HTTPS.",
  private_name: "its address means something only inside your own network.",
  other_port: "they only connect to the usual port of HTTPS, 443.",
};

interface CopyableProps {
  line: Line;
  description?: ReactNode;
  /** For the one line of a step, whose title says what the line is for. */
  hideLabel?: boolean;
}

function Copyable({ line, description, hideLabel = false }: CopyableProps) {
  return (
    <CopyField
      label={line.label}
      hideLabel={hideLabel}
      value={line.copied}
      // Only a line with the token in it shows something else than it copies.
      {...(line.shown !== line.copied && { shown: line.shown })}
      description={description}
    />
  );
}

function Step({ title, children }: { title: string; children: ReactNode }) {
  const titleId = useId();
  return (
    // The item itself stays a list item, which is what draws its number.
    <li aria-labelledby={titleId} className="pl-1 marker:font-medium marker:text-ink-muted">
      <div className="flex flex-col gap-2.5">
        <p id={titleId} className="text-sm font-medium text-ink">
          {title}
        </p>
        {children}
      </div>
    </li>
  );
}

/** Where the person gets the token to paste: from the field above, or from when they made it. */
type TokenAt = "above" | "copied_before";

const pasteFrom: Record<TokenAt, string> = {
  above: "It asks for the token: paste the one from above.",
  copied_before: "It asks for the token: paste the one you copied when you made it.",
};

/**
 * With `ztl`, Zettel's command line, which keeps the token and passes the program's requests on.
 * The token is in none of these lines, and so in no settings file that a model can read.
 */
function OnThisComputer({ tokenAt }: { tokenAt: TokenAt }) {
  const { slug } = useWorkspace();
  const origin = window.location.origin;
  const login = loginLine({ origin, workspace: slug });
  return (
    <ol className="flex list-decimal flex-col gap-5 pl-5 text-sm">
      <Step title="Install ztl, Zettel's command line, where the program runs.">
        <Copyable
          line={installLine}
          hideLabel
          description="There is no download of ztl yet: run this in a copy of Zettel's code. ztl --version says whether it is there already."
        />
      </Step>
      <Step title="Sign ztl in.">
        <Copyable
          line={login}
          hideLabel
          description={
            <>
              {pasteFrom[tokenAt]} ztl keeps it in a file that only you can read, so it is in none
              of these lines.
              {forZtl(origin) === "needs_consent" && (
                <span className="mt-1 block">
                  This server has no HTTPS, so whoever is on the way can read the token and every
                  page. ztl refuses to sign in to it unless you add{" "}
                  <span className="font-mono">--insecure-http</span> to this line.
                </span>
              )}
            </>
          }
        />
      </Step>
      <Step title="Tell the program to start ztl.">
        {localOrder.map((client) => (
          <Copyable key={client} line={localLines[client]} />
        ))}
      </Step>
    </ol>
  );
}

interface OnTheInternetProps {
  /** The token, while it is on the screen anyway, or `null` once it is gone. */
  token: string | null;
  /** Shows the other way, for a server that the internet cannot reach. */
  onUseZtl: () => void;
}

/** With the address of the connection and the token in a header, for whatever cannot run `ztl`. */
function OnTheInternet({ token, onUseZtl }: OnTheInternetProps) {
  const origin = window.location.origin;
  const reach = reachOf(origin);
  const lines = remoteLines(origin, token);
  const aboutToken =
    token === null
      ? `Put your token in place of ${MASK}. It was shown only when the token was made.`
      : "The token is copied with it, and not shown here.";
  return (
    <div className="flex flex-col gap-4">
      {reach.from === "here" && (
        <Callout
          tone="warn"
          action={
            <Button size="sm" onClick={onUseZtl}>
              Use ztl instead
            </Button>
          }
        >
          claude.ai and the connectors of Claude Desktop connect from Anthropic's computers, not
          from yours. They cannot reach {origin}: {unreachable[reach.why]} A program on this
          computer can, through ztl.
        </Callout>
      )}
      <Copyable
        line={lines.address}
        description="On claude.ai: add a custom connector with this address, and choose API key."
      />
      <Copyable line={lines.header} description={aboutToken} />
      <Copyable
        line={lines.plainAddress}
        description="A service that can only sign in with OAuth, such as ChatGPT, cannot connect."
      />
      <Copyable line={lines.claudeCode} description={aboutToken} />
    </div>
  );
}

export interface ConnectGuideProps {
  /**
   * The token, while its dialog shows it. It is copied with the lines that need it, and shown in
   * none. `null` when the lines are looked up again later.
   */
  token: string | null;
}

/**
 * How to connect a program or an AI assistant with a token, as lines to copy: through `ztl` on
 * the same computer, or with the address and a header for a service on the internet.
 */
export function ConnectGuide({ token }: ConnectGuideProps) {
  const [way, setWay] = useState<Way>("here");
  return (
    <Tabs
      value={way}
      onValueChange={(value) => {
        const chosen = ways.find((one) => one === value);
        if (chosen !== undefined) setWay(chosen);
      }}
    >
      <TabList aria-label="How the program connects">
        {ways.map((one) => (
          <Tab key={one} value={one}>
            {wayNames[one]}
          </Tab>
        ))}
      </TabList>
      <TabPanel value="here" className="pt-4">
        <OnThisComputer tokenAt={token === null ? "copied_before" : "above"} />
      </TabPanel>
      <TabPanel value="internet" className="pt-4">
        <OnTheInternet token={token} onUseZtl={() => setWay("here")} />
      </TabPanel>
    </Tabs>
  );
}
