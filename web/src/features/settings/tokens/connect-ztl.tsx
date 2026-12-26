import type { ReactNode } from "react";

import { installLine, loginLine, ztl } from "./connect-lines";
import {
  Copyable,
  Outside,
  Remark,
  Step,
  Steps,
  tokenFrom,
  Way,
  type Connecting,
} from "./connect-parts";
import { forZtl } from "./server-address";

/**
 * What to know about `ztl` before starting on it: what it is good for, and that for now it has to
 * be built. The sentence about building goes the day `ztl.download` has an address.
 */
export const ztlNeeds =
  ztl.download === null
    ? "There is no download of ztl yet, so this needs somebody who can build software."
    : "ztl is a small program to download.";

/** Gets `ztl` onto the computer: by a download once there is one, and by building it until then. */
function Install() {
  if (ztl.download !== null) {
    return (
      <Step title="Install ztl, Zettel's command line, where the program runs.">
        <Remark>
          <Outside to={ztl.download}>Download ztl</Outside>, and put it where your programs are. ztl
          --version says whether it is there.
        </Remark>
      </Step>
    );
  }
  return (
    <Step title="Build ztl, Zettel's command line, where the program runs.">
      <Copyable
        line={installLine}
        hideLabel
        description={
          <>
            Run this in a copy of Zettel's source code, with{" "}
            <Outside to="https://mise.jdx.dev">mise</Outside> installed. It puts ztl into
            ~/.cargo/bin, which has to be in your PATH: ztl --version says whether it is found.
          </>
        }
      />
    </Step>
  );
}

function SignIn({ target, token }: Connecting) {
  return (
    <Step title="Sign ztl in, under a name for this token alone.">
      <Copyable
        line={loginLine(target)}
        hideLabel
        description={
          <>
            It asks for the token: paste {tokenFrom(token)}. ztl keeps it in a file that only you
            can read, under the profile {target.names.profile}, so it is in none of these lines.
            {forZtl(target.origin) === "needs_consent" && (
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
  );
}

export interface ZtlWayProps extends Connecting {
  /** `null` where `ztl` is the only way, and what is around says so. */
  title: string | null;
  /** The steps after `ztl` is installed and signed in: what the program is told. */
  children: ReactNode;
}

/**
 * Through `ztl`, which keeps the token and passes the program's requests on. The token is in none
 * of its lines, and so in no settings file that a model can read.
 */
export function ZtlWay({ title, children, ...connecting }: ZtlWayProps) {
  const steps = (
    <Steps>
      <Install />
      <SignIn {...connecting} />
      {children}
    </Steps>
  );
  if (title === null) return steps;
  return (
    <Way
      title={title}
      about={`ztl is Zettel's command line. It keeps the token to itself, so the token is in no file of the program. ${ztlNeeds}`}
    >
      {steps}
    </Way>
  );
}

/**
 * Two ways in the order to offer them: the one that a person can really do comes first. That is
 * the one without `ztl` for as long as `ztl` has to be built, and `ztl` once it can be downloaded.
 */
export function inOrder<Part>(withoutZtl: Part, withZtl: Part): [Part, Part] {
  return ztl.download === null ? [withoutZtl, withZtl] : [withZtl, withoutZtl];
}
