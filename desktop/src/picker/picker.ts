/** The screen that chooses a server. It asks the main process for everything and decides nothing itself. */
import type {
  Checked,
  ListedServer,
  Refusal,
  ShortcutState,
  Status,
  ZettelPicker,
} from "../shared/picker.ts";

declare global {
  interface Window {
    readonly zettelPicker: ZettelPicker;
  }
}

const picker = window.zettelPicker;

const REFUSED = {
  empty: "Type the address of your server.",
  not_an_address: "That is not an address.",
  scheme: "Only an address that begins with https:// or http:// can be a server.",
  credentials:
    "Leave the name and the password out of the address. You sign in on the next screen.",
  unreachable: "Nothing answered at that address.",
  certificate:
    "The certificate of that address is not one that this computer trusts, so the app does not go on.",
  no_https:
    "That address does not answer with https. If your server uses plain http, type http:// in front of the address.",
  elsewhere:
    "That address sends on to another place. Type the address at which the server itself answers.",
  not_zettel: "Something answered there, but it is not a Zettel server.",
} as const satisfies Record<Refusal, string>;

/** What is said about the shortcut: the words before the command, and whether the command is named. */
const SHORTCUT = {
  registered: (keys) => [`Quick capture opens with ${keys}.`, false],
  taken: (keys) => [
    `${keys} could not be taken for quick capture, because another program has it. Quick capture is in the menu of the tray icon, and this command opens it too:`,
    true,
  ],
  asked: (keys) => [
    `${keys} was asked for as the key of quick capture, but this desktop does not say whether it works. If it does not, give a key to this command in the settings of your desktop:`,
    true,
  ],
} as const satisfies Record<ShortcutState, (keys: string) => readonly [string, boolean]>;

function part<Kind extends HTMLElement>(id: string, kind: new () => Kind): Kind {
  const found = document.getElementById(id);
  if (!(found instanceof kind)) throw new Error(`the screen has no ${id}`);
  return found;
}

const parts = {
  problem: part("problem", HTMLElement),
  form: part("check", HTMLFormElement),
  address: part("address", HTMLInputElement),
  ask: part("ask", HTMLButtonElement),
  refused: part("refused", HTMLElement),
  found: part("found", HTMLElement),
  answer: part("answer", HTMLElement),
  plain: part("plain", HTMLElement),
  use: part("use", HTMLButtonElement),
  remembered: part("remembered", HTMLElement),
  servers: part("servers", HTMLUListElement),
  version: part("version", HTMLElement),
  releases: part("releases", HTMLButtonElement),
  shortcut: part("shortcut", HTMLElement),
};

/** The check that "Use this server" is about. */
let ticket: string | null = null;

function say(where: HTMLElement, text: string | null): void {
  where.textContent = text ?? "";
  where.hidden = text === null;
}

/** What the screen says of a server that answered. Each part is the shell's own, or checked by it. */
function answers(version: string | null, origin: string): string {
  if (version === null) return `Zettel answers at ${origin}, in a version that it does not say.`;
  return `Zettel ${version} answers at ${origin}.`;
}

function showChecked(checked: Checked | null): void {
  ticket = checked?.kind === "found" ? checked.ticket : null;
  say(parts.refused, checked?.kind === "refused" ? REFUSED[checked.why] : null);
  parts.found.hidden = checked?.kind !== "found";
  if (checked?.kind !== "found") return;
  parts.answer.textContent = answers(checked.version, checked.origin);
  parts.plain.hidden = !checked.plain;
}

function element(tag: string, className: string, text: string): HTMLElement {
  const made = document.createElement(tag);
  made.className = className;
  made.textContent = text;
  return made;
}

function button(text: string, pressed: (self: HTMLButtonElement) => void): HTMLButtonElement {
  const made = document.createElement("button");
  made.type = "button";
  made.textContent = text;
  made.addEventListener("click", () => {
    pressed(made);
  });
  return made;
}

/** Runs something that asks the main process, and says so if it fails. */
function ask(run: () => Promise<void>): void {
  run().catch(() => {
    say(parts.problem, "The app could not do that. Close it and start it again.");
  });
}

function row(server: ListedServer): HTMLLIElement {
  const item = document.createElement("li");
  const where = element("span", "where", server.origin);
  if (server.chosen) where.append(element("span", "mark chosen", "chosen"));
  if (server.plain) where.append(element("span", "mark plain", "plain http"));
  const open = button("Open", () => {
    ask(async () => {
      await picker.open(server.id);
    });
  });
  // Forgetting signs out and removes what the server left here, so it takes a second press.
  const forget = button("Forget", (self) => {
    if (self.dataset["sure"] !== "yes") {
      self.dataset["sure"] = "yes";
      self.textContent = "Forget and sign out here?";
      return;
    }
    ask(async () => {
      await picker.forget(server.id);
      await showServers();
    });
  });
  // Every row has the same two buttons, so each is described by the address beside it.
  where.id = `server-${server.id}`;
  for (const each of [open, forget]) each.setAttribute("aria-describedby", where.id);
  item.append(where, open, forget);
  return item;
}

async function showServers(): Promise<void> {
  const servers = await picker.servers();
  parts.servers.replaceChildren(...servers.map(row));
  parts.remembered.hidden = servers.length === 0;
}

function showStatus(status: Status): void {
  say(parts.problem, status.problem);
  parts.version.textContent = `Version ${status.version}`;
  document.title = `Zettel ${status.version}`;
  const [words, withCommand] = SHORTCUT[status.shortcut.state](status.shortcut.keys);
  parts.shortcut.replaceChildren(words);
  if (withCommand) parts.shortcut.append(" ", element("code", "", status.shortcut.command));
}

function followTheme(): void {
  const dark = window.matchMedia("(prefers-color-scheme: dark)");
  const set = (): void => {
    document.documentElement.dataset["theme"] = dark.matches ? "dark" : "light";
  };
  dark.addEventListener("change", set);
  set();
}

parts.form.addEventListener("submit", (event) => {
  event.preventDefault();
  showChecked(null);
  parts.ask.disabled = true;
  ask(async () => {
    try {
      showChecked(await picker.check(parts.address.value));
    } finally {
      parts.ask.disabled = false;
    }
  });
});

parts.use.addEventListener("click", () => {
  const checked = ticket;
  if (checked === null) return;
  ask(async () => {
    // `false`: the check is too old. Asking again is all there is to do.
    if (!(await picker.remember(checked))) showChecked(null);
  });
});

parts.releases.addEventListener("click", () => {
  ask(() => picker.showReleases());
});

followTheme();
ask(async () => {
  showStatus(await picker.status());
  await showServers();
});
