import { direct, viaZtl } from "./connect-lines";
import { aboutTokenIn, Copyable, Remark, Step, Steps, Way, type Connecting } from "./connect-parts";
import { inOrder, ZtlWay, ztlNeeds } from "./connect-ztl";

const mono = "font-mono";

/**
 * Claude Code takes an address and a header, or starts `ztl`. Both lines add the server for every
 * folder: without `--scope user` Claude Code knows it only in the folder where the line was run.
 */
export function ClaudeCode({ target, token }: Connecting) {
  const { server } = target.names;
  const check = (
    <Step title="Start Claude Code and type /mcp.">
      <Remark>
        <span className={mono}>{server}</span> is in the list, as connected, in every folder.
      </Remark>
    </Step>
  );
  const short = (
    <Way key="short" title="With one command">
      <Steps>
        <Step title="Run this in a terminal.">
          <Copyable
            line={direct.claudeCode(target, token)}
            hideLabel
            description={`${aboutTokenIn(token)} Claude Code then keeps the token in its settings, the file ~/.claude.json, and your shell keeps the command in its history: any program that reads your files can find it in both.`}
          />
        </Step>
        {check}
      </Steps>
    </Way>
  );
  const withZtl = (
    <ZtlWay
      key="ztl"
      title="With ztl, which keeps the token to itself"
      target={target}
      token={token}
    >
      <Step title="Tell Claude Code to start ztl.">
        <Copyable line={viaZtl.claude_code(target.names)} hideLabel />
      </Step>
      {check}
    </ZtlWay>
  );
  return <>{inOrder(short, withZtl)}</>;
}

/** Codex takes an address and reads the token from a variable, or starts `ztl`. */
export function Codex({ target, token }: Connecting) {
  const { variable } = target.names;
  const short = (
    <Way key="short" title="With an address and a variable">
      <Steps>
        <Step title="Tell Codex where Zettel is.">
          <Copyable
            line={direct.codexAdd(target)}
            hideLabel
            description={
              <>
                The token is not in this line. Codex reads it from the variable{" "}
                <span className={mono}>{variable}</span> each time it starts.
              </>
            }
          />
        </Step>
        <Step title="Set that variable wherever Codex starts.">
          <Copyable
            line={direct.codexVariable(target, token)}
            hideLabel
            description={`${aboutTokenIn(token)} Put the line into the file that your shell reads when it starts, ~/.zshrc or ~/.bashrc for most, and open a new terminal. The token is in that file then, where any program that you start can read it.`}
          />
        </Step>
      </Steps>
    </Way>
  );
  const withZtl = (
    <ZtlWay
      key="ztl"
      title="With ztl, which keeps the token to itself"
      target={target}
      token={token}
    >
      <Step title="Tell Codex to start ztl.">
        <Copyable line={viaZtl.codex(target.names)} hideLabel />
      </Step>
    </ZtlWay>
  );
  return <>{inOrder(short, withZtl)}</>;
}

/** Claude Desktop starts programs, and reads which ones from a file. It needs `ztl`. */
export function ClaudeDesktop({ target, token }: Connecting) {
  const { server } = target.names;
  return (
    <>
      <Remark>
        Claude Desktop reaches Zettel through a program that it starts on your computer, and that
        program is ztl. {ztlNeeds} Its connectors are those of claude.ai: choose claude.ai above for
        them.
      </Remark>
      <ZtlWay title={null} target={target} token={token}>
        <Step title="In Claude Desktop, open Settings, then Developer, and press “Edit Config”.">
          <Remark>
            That shows the file <span className={mono}>claude_desktop_config.json</span>. Open it in
            an editor.
          </Remark>
        </Step>
        <Step title="Put Zettel into that file, and save it.">
          <Copyable
            line={viaZtl.claude_desktop(target.names)}
            hideLabel
            description={
              <>
                This is the whole file, for one that was empty. If yours has “mcpServers” already,
                keep what is there and add only the part that begins with{" "}
                <span className={mono}>"{server}"</span> to it.
              </>
            }
          />
        </Step>
        <Step title="Quit Claude Desktop completely, and start it again.">
          <Remark>
            It reads the file only when it starts. If it does not find ztl, write the whole path in
            place of <span className={mono}>ztl</span> in the file: in a terminal,{" "}
            <span className={mono}>which ztl</span> prints it.
          </Remark>
        </Step>
      </ZtlWay>
    </>
  );
}
