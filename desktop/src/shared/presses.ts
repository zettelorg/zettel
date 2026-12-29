/**
 * The ways in which a person presses something in a window, and what each of the two witnesses of a press
 * gets of it. The main process sees every input of a window before any page does, as the browser names
 * it there. The page of the window hears an event on its own document. A press counts only when both have
 * it (`main/inputs.ts`), so the two have to speak of the same moment: where the finger, the button or the
 * key goes down. What comes of that later, as the tap that the browser makes of a finger which was lifted,
 * is no moment that a page has heard of yet.
 *
 * This is the one table of it. A way to press that only one of the two knew would be a press that never
 * counts, or one that waits for somebody to claim it.
 *
 * The main process is told of a press by three events of a window (`main/guard.ts`), and not every press
 * comes by each of them. A finger comes by one alone, which was not seen to tell of what happens inside a
 * frame of another site: a finger there may be a press that this process never sees.
 */

/** What the page hears: a pointer of one kind going down, or a key. */
export type Heard =
  | { readonly event: "pointerdown"; readonly pointer: string }
  | { readonly event: "keydown" };

/** One way to press something. */
export interface Way {
  /** The inputs by which the main process is told of it. One press may be told by more than one. */
  readonly seen: readonly [string, ...string[]];
  readonly heard: Heard;
}

/**
 * A pen is told to the main process as a mouse or as a finger, by the system that it is on. A key is told
 * twice, once before the app's own keys are looked at and once after.
 */
export const WAYS = {
  mouse: { seen: ["mouseDown"], heard: { event: "pointerdown", pointer: "mouse" } },
  finger: { seen: ["touchStart"], heard: { event: "pointerdown", pointer: "touch" } },
  pen: { seen: ["mouseDown", "touchStart"], heard: { event: "pointerdown", pointer: "pen" } },
  key: { seen: ["keyDown", "rawKeyDown"], heard: { event: "keydown" } },
} as const satisfies Record<string, Way>;

export type WayName = keyof typeof WAYS;

const ALL: readonly Way[] = Object.values(WAYS);

/** Whether an input that the main process sees is a person pressing something. */
export function isSeen(type: string): boolean {
  return ALL.some(({ seen }) => seen.includes(type));
}

/**
 * What the page hears when a press that it heard in one of these ways is taken back: the browser takes a
 * pointer for itself after it went down, to scroll, to zoom or to drag what is under it, and no click
 * comes of that press. A key is not taken back.
 *
 * The link that the pointer went down on is then nobody's to follow, and the page says so
 * (`main/inputs.ts`, `tookBack`). Of this the page is the one witness: its word alone is taken, since all
 * that it can do with it is give a link up.
 */
export const TAKEN_BACK = { pointerdown: "pointercancel", keydown: null } as const satisfies Record<
  Heard["event"],
  string | null
>;

/** The events of a document that the page has to listen for: the presses, and what takes one back. */
export const HEARD: readonly string[] = [
  ...new Set(
    ALL.flatMap(({ heard }) => [heard.event, TAKEN_BACK[heard.event]]).filter(
      (event) => event !== null,
    ),
  ),
];

/** Whether an event of a document is one of the ways: for a pointer, `pointer` is its kind. */
export function isHeard(event: string, pointer: string | undefined): boolean {
  return ALL.some(
    ({ heard }) =>
      heard.event === event && (heard.event === "keydown" || heard.pointer === pointer),
  );
}

/** Whether an event of a document says that the press of a pointer of this kind was taken back. */
export function isTakenBack(event: string, pointer: string | undefined): boolean {
  return ALL.some(
    ({ heard }) =>
      heard.event === "pointerdown" &&
      TAKEN_BACK[heard.event] === event &&
      heard.pointer === pointer,
  );
}
