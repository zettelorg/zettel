import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { renderApp } from "@/test/render-app";

import { remembered } from "../test-data";
import { ztl } from "./connect-lines";
import {
  backup,
  choose,
  chooseProgram,
  chooseWhere,
  EVERYWHERE,
  openForm,
  path,
  secret,
  serve,
  unused,
  W,
} from "./tokens-setup";

const made = { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) };
// Where the tests' browser is. A real one is at the address of the server.
const origin = window.location.origin;
// What "Backup script", whose token ends in a1b2, is connected as.
const PROFILE = "backup-script-a1b2";
const SERVER = `zettel-${PROFILE}`;

/** Makes a token, and answers with the dialog that shows it. */
async function makeOne(user: UserEvent) {
  const form = await openForm(user);
  await user.type(within(form).getByLabelText("Name"), "Backup script");
  await chooseWhere(user, form, EVERYWHERE);
  await user.click(within(form).getByRole("button", { name: "Create token" }));
  return screen.findByRole("dialog", { name: "Copy your new token" });
}

const field = (within_: HTMLElement, name: string) => within(within_).getByLabelText(name);
/** What a field holds. */
const valueOf = (input: HTMLElement) => (input instanceof HTMLInputElement ? input.value : "");
const way = (within_: HTMLElement, name: string | RegExp) =>
  within(within_).getByRole("region", { name });

/** Every place in the dialog where the token itself is written out. */
function placesWithSecret(dialog: HTMLElement): string[] {
  const inFields = within(dialog)
    .getAllByRole("textbox")
    .filter((input) => input instanceof HTMLInputElement && input.value.includes(secret))
    .map((input) => input.getAttribute("aria-labelledby") ?? "a field");
  const inText = dialog.textContent.includes(secret) ? ["the text"] : [];
  return [...inFields, ...inText];
}

async function start(user: UserEvent) {
  serve("member", made);
  const rendered = renderApp(path);
  const dialog = await makeOne(user);
  const guide = within(dialog).getByRole("region", { name: "Connect a program" });
  return { ...rendered, dialog, guide };
}

describe("next to a new token", () => {
  it("asks which program first, and shows no steps before", async () => {
    const user = userEvent.setup();
    const { guide } = await start(user);

    const which = within(guide).getByRole("combobox", {
      name: "Which program do you want to connect?",
    });
    expect(which).toHaveTextContent("Choose a program");
    expect(within(guide).queryByRole("listitem")).not.toBeInTheDocument();
    expect(within(guide).queryByRole("textbox")).not.toBeInTheDocument();

    await user.click(which);
    const offered = within(await screen.findByRole("listbox")).getAllByRole("option");
    expect(offered.map((option) => option.textContent)).toEqual([
      "Claude Code",
      "Claude Desktop",
      "claude.ai",
      "Codex",
      "Another program or service",
    ]);
  });

  // As long as ztl has to be built, the way that a person can really go comes first.
  it("gives Claude Code one command first, and says where the token is kept then", async () => {
    const user = userEvent.setup();
    const { guide, dialog, queryClient } = await start(user);
    await chooseProgram(user, guide, "Claude Code");

    const ways = within(guide).getAllByRole("region");
    expect(ways.map((one) => within(one).getByRole("heading").textContent)).toEqual([
      "With one command",
      "With ztl, which keeps the token to itself",
    ]);
    const short = way(guide, "With one command");
    const command = field(short, "Add Zettel to Claude Code");
    expect(command).toHaveValue(
      `claude mcp add --transport http --scope user ${SERVER} "${origin}/api/mcp?tools=all" --header "Authorization: Bearer ztl_pat_…"`,
    );
    expect(short).toHaveTextContent(
      "The token is copied with it, and not shown here. Claude Code then keeps the token in its settings, the file ~/.claude.json, and your shell keeps the command in its history: any program that reads your files can find it in both.",
    );
    expect(short).toHaveTextContent(`${SERVER} is in the list, as connected, in every folder.`);

    await user.click(within(short).getByRole("button", { name: "Copy Add Zettel to Claude Code" }));
    expect(await navigator.clipboard.readText()).toContain(`Bearer ${secret}"`);
    // Copied on purpose, and still nowhere but in its own field, and kept nowhere.
    expect(valueOf(command)).toContain("ztl_pat_…");
    const token = field(dialog, "Token").getAttribute("aria-labelledby");
    expect(placesWithSecret(dialog)).toEqual([token]);
    expect(remembered(queryClient)).not.toContain(secret);
  });

  it("gives the way through ztl second, for somebody who can build software, under a profile of this token", async () => {
    const user = userEvent.setup();
    const { guide } = await start(user);
    await chooseProgram(user, guide, "Claude Code");

    const through = way(guide, /^With ztl/);
    expect(through).toHaveTextContent(
      "ztl is Zettel's command line. It keeps the token to itself, so the token is in no file of the program. There is no download of ztl yet, so this needs somebody who can build software.",
    );
    expect(within(through).getAllByRole("listitem")).toHaveLength(4);
    expect(field(through, "Build and install ztl")).toHaveValue(
      "mise x -- cargo install --locked --path crates/cli",
    );
    expect(within(through).getByRole("link", { name: "mise" })).toHaveAttribute(
      "href",
      "https://mise.jdx.dev",
    );
    expect(field(through, "Sign ztl in")).toHaveValue(
      `ztl login --profile ${PROFILE} --server "${origin}" --workspace family`,
    );
    expect(through).toHaveTextContent(
      `It asks for the token: paste the one from the field above. ztl keeps it in a file that only you can read, under the profile ${PROFILE}`,
    );
    // The tests' browser is on this computer, where ztl needs no HTTPS.
    expect(through).not.toHaveTextContent("--insecure-http");
    expect(field(through, "Add Zettel to Claude Code")).toHaveValue(
      `claude mcp add --scope user ${SERVER} -- ztl mcp --profile ${PROFILE} --tools all`,
    );
    for (const input of within(through).getAllByRole("textbox")) {
      expect(valueOf(input)).not.toContain("ztl_pat_");
    }
  });

  it("gives Codex an address and a variable, and the token only in the line for that variable", async () => {
    const user = userEvent.setup();
    const { guide, dialog } = await start(user);
    await chooseProgram(user, guide, "Codex");

    const short = way(guide, "With an address and a variable");
    expect(field(short, "Add Zettel to Codex")).toHaveValue(
      `codex mcp add ${SERVER} --url "${origin}/api/mcp" --bearer-token-env-var ZETTEL_TOKEN_BACKUP_SCRIPT_A1B2`,
    );
    expect(field(short, "The variable with the token")).toHaveValue(
      'export ZETTEL_TOKEN_BACKUP_SCRIPT_A1B2="ztl_pat_…"',
    );
    expect(short).toHaveTextContent(
      "The token is in that file then, where any program that you start can read it.",
    );
    await user.click(
      within(short).getByRole("button", { name: "Copy The variable with the token" }),
    );
    expect(await navigator.clipboard.readText()).toBe(
      `export ZETTEL_TOKEN_BACKUP_SCRIPT_A1B2="${secret}"`,
    );
    expect(field(way(guide, /^With ztl/), "Add Zettel to Codex")).toHaveValue(
      `codex mcp add ${SERVER} -- ztl mcp --profile ${PROFILE}`,
    );
    const token = field(dialog, "Token").getAttribute("aria-labelledby");
    expect(placesWithSecret(dialog)).toEqual([token]);
  });

  it("says plainly that Claude Desktop needs ztl for now, and which file to change how", async () => {
    const user = userEvent.setup();
    const { guide } = await start(user);
    await chooseProgram(user, guide, "Claude Desktop");

    expect(guide).toHaveTextContent(
      "Claude Desktop reaches Zettel through a program that it starts on your computer, and that program is ztl. There is no download of ztl yet, so this needs somebody who can build software.",
    );
    const steps = within(guide).getAllByRole("listitem");
    expect(steps.map((step) => within(step).getAllByRole("paragraph")[0]?.textContent)).toEqual([
      "Build ztl, Zettel's command line, where the program runs.",
      "Sign ztl in, under a name for this token alone.",
      "In Claude Desktop, open Settings, then Developer, and press “Edit Config”.",
      "Put Zettel into that file, and save it.",
      "Quit Claude Desktop completely, and start it again.",
    ]);
    expect(JSON.parse(valueOf(field(guide, "What goes into the file")))).toEqual({
      mcpServers: {
        [SERVER]: { command: "ztl", args: ["mcp", "--profile", PROFILE, "--tools", "all"] },
      },
    });
    expect(guide).toHaveTextContent(
      `If yours has “mcpServers” already, keep what is there and add only the part that begins with "${SERVER}" to it.`,
    );
    expect(guide).toHaveTextContent("If it does not find ztl, write the whole path");
  });

  // The tests' browser is at http://localhost, as a server at home may be.
  it("says that claude.ai cannot reach this server, and shows Claude Code when asked", async () => {
    const user = userEvent.setup();
    const { guide } = await start(user);
    await chooseProgram(user, guide, "claude.ai");

    expect(within(guide).getByRole("note")).toHaveTextContent(
      `claude.ai connects from Anthropic's computers, not from yours. They cannot reach ${origin}: its address has no HTTPS. Claude Code and Claude Desktop run on your computer, and can.`,
    );
    // Steps that cannot work are not offered.
    expect(within(guide).queryByRole("listitem")).not.toBeInTheDocument();

    await user.click(within(guide).getByRole("button", { name: "Show Claude Code instead" }));
    const which = within(guide).getByRole("combobox", {
      name: "Which program do you want to connect?",
    });
    expect(which).toHaveTextContent("Claude Code");
    // What was pressed is gone, and the focus is not lost with it.
    expect(which).toHaveFocus();
    expect(way(guide, "With one command")).toBeVisible();
  });

  it("gives another program the address and the whole header, which shows a stand-in for the token", async () => {
    const user = userEvent.setup();
    const { guide, dialog } = await start(user);
    await chooseProgram(user, guide, "Another program or service");

    const plain = way(guide, "With an address and a header");
    expect(field(plain, "Address")).toHaveValue(`${origin}/api/mcp`);
    expect(field(plain, "Header")).toHaveValue("Authorization: Bearer ztl_pat_…");
    expect(plain).toHaveTextContent("One that can only sign in with OAuth, such as ChatGPT");
    expect(plain).toHaveTextContent(`A service on the internet cannot reach ${origin}`);
    await user.click(within(plain).getByRole("button", { name: "Copy Header" }));
    expect(await navigator.clipboard.readText()).toBe(`Authorization: Bearer ${secret}`);
    const token = field(dialog, "Token").getAttribute("aria-labelledby");
    expect(placesWithSecret(dialog)).toEqual([token]);
    expect(JSON.parse(valueOf(field(guide, "For a file with “mcpServers”")))).toEqual({
      mcpServers: { [SERVER]: { command: "ztl", args: ["mcp", "--profile", PROFILE] } },
    });
  });

  it("takes the lines away with the token", async () => {
    const user = userEvent.setup();
    const { guide, dialog } = await start(user);
    await chooseProgram(user, guide, "Claude Code");

    await user.click(within(dialog).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.body.innerHTML).not.toContain(secret);
    expect(document.body.innerHTML).not.toContain("ztl login");
  });
});

describe("for a token that was made before", () => {
  async function again(user: UserEvent, token: string) {
    await choose(user, token, "Connect a program…");
    return screen.findByRole("dialog", { name: `Connect a program with “${token}”` });
  }

  it("shows the same lines again, and says that the token itself is not among them", async () => {
    const user = userEvent.setup();
    serve("member");
    renderApp(path);

    const dialog = await again(user, "Backup script");
    expect(dialog).toHaveTextContent(
      "You need the token itself, which was shown once when you made it. If it is lost, revoke this token and make a new one.",
    );
    await chooseProgram(user, dialog, "Claude Code");
    expect(field(dialog, "Sign ztl in")).toHaveValue(
      `ztl login --profile ${PROFILE} --server "${origin}" --workspace family`,
    );
    expect(dialog).toHaveTextContent(
      "It asks for the token: paste the one you copied when you made it.",
    );
    const short = way(dialog, "With one command");
    expect(short).toHaveTextContent(
      "Put your token where the line has ztl_pat_…: it was shown only when the token was made.",
    );
    await user.click(within(short).getByRole("button", { name: "Copy Add Zettel to Claude Code" }));
    expect(await navigator.clipboard.readText()).toContain('Bearer ztl_pat_…"');

    await user.click(within(dialog).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  // With one profile for all, signing ztl in for the second program gave its token to the first.
  it("connects every token under names of its own", async () => {
    const user = userEvent.setup();
    serve("member");
    renderApp(path);

    const lines = async (token: string) => {
      const dialog = await again(user, token);
      await chooseProgram(user, dialog, "Claude Code");
      const through = way(dialog, /^With ztl/);
      const found = [
        field(through, "Sign ztl in"),
        field(through, "Add Zettel to Claude Code"),
        field(way(dialog, "With one command"), "Add Zettel to Claude Code"),
      ].map(valueOf);
      await user.click(within(dialog).getByRole("button", { name: "Done" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      return found;
    };
    const first = await lines(backup.name);
    const second = await lines(unused.name);
    for (const line of first) expect(line).toContain("backup-script-a1b2");
    for (const line of second) {
      expect(line).toContain("importer-9f0c");
      expect(line).not.toContain("backup-script");
    }
  });
});

describe("once ztl can be downloaded", () => {
  it("offers ztl first, with a link in place of the line that builds it", async () => {
    ztl.download = "https://example.org/ztl";
    try {
      const user = userEvent.setup();
      serve("member");
      renderApp(path);
      await choose(user, "Backup script", "Connect a program…");
      const dialog = await screen.findByRole("dialog");
      await chooseProgram(user, dialog, "Claude Code");

      const ways = within(dialog).getAllByRole("region");
      expect(ways.map((one) => within(one).getByRole("heading").textContent)).toEqual([
        "With ztl, which keeps the token to itself",
        "With one command",
      ]);
      expect(within(dialog).getByRole("link", { name: "Download ztl" })).toHaveAttribute(
        "href",
        "https://example.org/ztl",
      );
      expect(within(dialog).queryByLabelText("Build and install ztl")).not.toBeInTheDocument();
    } finally {
      ztl.download = null;
    }
  });
});
