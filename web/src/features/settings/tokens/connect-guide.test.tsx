import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { renderApp } from "@/test/render-app";

import { remembered } from "../test-data";
import {
  backup,
  choose,
  chooseWhere,
  EVERYWHERE,
  openForm,
  path,
  secret,
  serve,
  W,
} from "./tokens-setup";

const made = { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) };
// Where the tests' browser is. A real one is at the address of the server.
const origin = window.location.origin;

/** Makes a token, and answers with the dialog that shows it. */
async function makeOne(user: UserEvent) {
  const form = await openForm(user);
  await user.type(within(form).getByLabelText("Name"), "Claude Code on the laptop");
  await chooseWhere(user, form, EVERYWHERE);
  await user.click(within(form).getByRole("button", { name: "Create token" }));
  return screen.findByRole("dialog", { name: "Copy your new token" });
}

const field = (within_: HTMLElement, name: string) => within(within_).getByLabelText(name);

/** Every place in the dialog where the token itself is written out. */
function placesWithSecret(dialog: HTMLElement): string[] {
  const inFields = within(dialog)
    .getAllByRole("textbox")
    .filter((input) => input instanceof HTMLInputElement && input.value.includes(secret))
    .map((input) => input.getAttribute("aria-labelledby") ?? "a field");
  const inText = dialog.textContent.includes(secret) ? ["the text"] : [];
  return [...inFields, ...inText];
}

describe("next to a new token", () => {
  it("says how to connect a program on this computer, in lines that hold no token", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const dialog = await makeOne(user);

    const guide = within(dialog).getByRole("region", { name: "Connect a program" });
    const tabs = within(guide).getAllByRole("tab");
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      "A program on this computer",
      "A service on the internet",
    ]);
    expect(tabs[0]).toHaveAttribute("aria-selected", "true");

    const steps = within(guide).getAllByRole("listitem");
    expect(steps.map((step) => step.getAttribute("aria-labelledby") !== null)).toEqual([
      true,
      true,
      true,
    ]);
    expect(field(guide, "Install ztl, in a copy of Zettel's code")).toHaveValue(
      "mise x -- cargo install --locked --path crates/cli",
    );
    expect(field(guide, "Sign ztl in")).toHaveValue(
      `ztl login --server ${origin} --workspace family`,
    );
    expect(guide).toHaveTextContent(
      "There is no download of ztl yet: run this in a copy of Zettel's code.",
    );
    expect(guide).toHaveTextContent("It asks for the token: paste the one from above.");
    // The tests' browser is on this computer, where ztl needs no HTTPS.
    expect(guide).not.toHaveTextContent("--insecure-http");
    expect(field(guide, "Claude Code")).toHaveValue("claude mcp add zettel -- ztl mcp --tools all");
    expect(field(guide, "Codex")).toHaveValue("codex mcp add zettel -- ztl mcp");
    expect(field(guide, "Claude Desktop, in its file of MCP servers")).toHaveValue(
      '{ "mcpServers": { "zettel": { "command": "ztl", "args": ["mcp", "--tools", "all"] } } }',
    );
  });

  it("shows the token in the one field that is for copying it, on both ways", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const dialog = await makeOne(user);
    const token = field(dialog, "Token").getAttribute("aria-labelledby");
    expect(placesWithSecret(dialog)).toEqual([token]);

    await user.click(within(dialog).getByRole("tab", { name: "A service on the internet" }));
    await within(dialog).findByLabelText("Header");
    expect(placesWithSecret(dialog)).toEqual([token]);
  });

  it("copies the token with the header and the command, which show a stand-in for it", async () => {
    const user = userEvent.setup();
    serve("member", made);
    const { queryClient } = renderApp(path);
    const dialog = await makeOne(user);
    await user.click(within(dialog).getByRole("tab", { name: "A service on the internet" }));

    const header = await within(dialog).findByLabelText("Header");
    expect(header).toHaveValue("Authorization: Bearer ztl_pat_…");
    expect(dialog).toHaveTextContent("The token is copied with it, and not shown here.");
    const copy = (what: string) =>
      user.click(within(dialog).getByRole("button", { name: `Copy ${what}` }));
    await copy("Header");
    expect(await navigator.clipboard.readText()).toBe(`Authorization: Bearer ${secret}`);

    const command = field(dialog, "Claude Code, without ztl");
    expect(command).toHaveValue(
      `claude mcp add --transport http zettel "${origin}/api/mcp?tools=all" --header "Authorization: Bearer ztl_pat_…"`,
    );
    await copy("Claude Code, without ztl");
    expect(await navigator.clipboard.readText()).toContain(`Bearer ${secret}"`);

    expect(field(dialog, "Address, for Claude")).toHaveValue(`${origin}/api/mcp?tools=all`);
    expect(field(dialog, "Address, for other services")).toHaveValue(`${origin}/api/mcp`);
    // Copied on purpose twice, and kept nowhere.
    expect(remembered(queryClient)).not.toContain(secret);
  });

  // The tests' browser is at http://localhost, as a server at home may be.
  it("says that Claude connects from the internet and cannot reach this server, and offers ztl", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const dialog = await makeOne(user);
    await user.click(within(dialog).getByRole("tab", { name: "A service on the internet" }));

    const notes = await within(dialog).findAllByRole("note");
    const warning = notes.find((note) => note.textContent.includes("Anthropic"));
    expect(warning).toHaveTextContent(
      `claude.ai and the connectors of Claude Desktop connect from Anthropic's computers, not from yours. They cannot reach ${origin}: its address has no HTTPS. A program on this computer can, through ztl.`,
    );

    await user.click(within(dialog).getByRole("button", { name: "Use ztl instead" }));
    expect(await within(dialog).findByLabelText("Sign ztl in")).toBeVisible();
    expect(within(dialog).getByRole("tab", { name: "A program on this computer" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("takes the lines away with the token", async () => {
    const user = userEvent.setup();
    serve("member", made);
    renderApp(path);
    const dialog = await makeOne(user);

    await user.click(within(dialog).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.body.innerHTML).not.toContain(secret);
    expect(document.body.innerHTML).not.toContain("ztl login");
  });
});

describe("for a token that was made before", () => {
  it("shows the same lines again, and says that the token itself is not among them", async () => {
    const user = userEvent.setup();
    serve("member");
    renderApp(path);

    await choose(user, "Backup script", "Connect a program…");
    const dialog = await screen.findByRole("dialog", {
      name: "Connect a program with “Backup script”",
    });
    expect(dialog).toHaveTextContent(
      "You need the token itself, which was shown once when you made it. If it is lost, revoke this token and make a new one.",
    );
    expect(dialog).toHaveTextContent(
      "It asks for the token: paste the one you copied when you made it.",
    );
    expect(field(dialog, "Sign ztl in")).toHaveValue(
      `ztl login --server ${origin} --workspace family`,
    );

    await user.click(within(dialog).getByRole("tab", { name: "A service on the internet" }));
    expect(await within(dialog).findByLabelText("Header")).toHaveValue(
      "Authorization: Bearer ztl_pat_…",
    );
    expect(dialog).toHaveTextContent(
      "Put your token in place of ztl_pat_…. It was shown only when the token was made.",
    );

    await user.click(within(dialog).getByRole("button", { name: "Done" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});
