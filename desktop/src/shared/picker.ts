/** What the screen that chooses a server and the main process say to each other. */

/** The scheme under which the app serves its own pages, and the place of the screen under it. */
export const PICKER_SCHEME = "zettel-app";
export const PICKER_HOST = "picker";
/** The address of the screen: the only page that gets `window.zettelPicker`. */
export const PICKER_PAGE = `${PICKER_SCHEME}://${PICKER_HOST}/index.html`;

/** A server that is remembered, as the screen shows it. */
export interface ListedServer {
  readonly id: string;
  readonly origin: string;
  /** Plain `http` to a machine other than this one: what is sent can be read on the way. */
  readonly plain: boolean;
  readonly chosen: boolean;
}

/** Why an address is not taken. */
export type Refusal =
  /** Nothing was typed. */
  | "empty"
  /** It is no address at all. */
  | "not_an_address"
  /** It has another scheme than `http` or `https`. */
  | "scheme"
  /** It has a name or a password in it. */
  | "credentials"
  /** Nothing answered there in time. */
  | "unreachable"
  /** Its certificate is not one that this computer trusts. */
  | "certificate"
  /** It was asked with `https` and does not speak it: a server of plain `http`, most likely. */
  | "no_https"
  /** It answered, but sends the browser to another place. */
  | "elsewhere"
  /** Something answered that is no Zettel. */
  | "not_zettel";

/** What came of checking an address. */
export type Checked =
  | { readonly kind: "refused"; readonly why: Refusal }
  /** A Zettel answered there. `ticket` names this check when the screen asks to remember it. */
  | {
      readonly kind: "found";
      readonly ticket: string;
      readonly origin: string;
      /** `null`: it is a Zettel, and what it gives as its version is none. */
      readonly version: string | null;
      readonly plain: boolean;
    };

/** Whether the shortcut for quick capture works. */
export type ShortcutState =
  /** The system took it. */
  | "registered"
  /** The system refused it: another program has it. */
  | "taken"
  /** It was asked for, and this desktop does not say whether it works. */
  | "asked";

/** What the screen shows besides the servers. */
export interface Status {
  readonly version: string;
  readonly releases: string;
  /** The keys of quick capture, whether they work, and the command that opens it when they do not. */
  readonly shortcut: {
    readonly keys: string;
    readonly state: ShortcutState;
    readonly command: string;
  };
  /** Why the screen is shown instead of the server, if a server could not be opened. */
  readonly problem: string | null;
}

/** `window.zettelPicker`, which only the screen that chooses a server has. */
export interface ZettelPicker {
  status(): Promise<Status>;
  servers(): Promise<ListedServer[]>;
  check(address: string): Promise<Checked>;
  /** Remembers the server of a check and opens it. `false`: the check is no longer known. */
  remember(ticket: string): Promise<boolean>;
  open(id: string): Promise<boolean>;
  forget(id: string): Promise<boolean>;
  showReleases(): Promise<void>;
}

export const PICKER_CHANNELS = {
  status: "picker:status",
  servers: "picker:servers",
  check: "picker:check",
  remember: "picker:remember",
  open: "picker:open",
  forget: "picker:forget",
  showReleases: "picker:releases",
} as const satisfies Record<keyof ZettelPicker, string>;
