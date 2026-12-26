/** Who the browser is signed in as from now on: an account's id, or `null` after a sign-out. */
interface PersonMessage {
  person: string | null;
}

let channel: BroadcastChannel | null = null;

/** Tells the app's other tabs. This one does not hear itself. */
export function announcePerson(person: string | null): void {
  const message: PersonMessage = { person };
  channel?.postMessage(message);
}

/** A tab may run another version of the app, so a message is read, not trusted. */
function readMessage(data: unknown): PersonMessage | null {
  if (typeof data !== "object" || data === null || !("person" in data)) return null;
  const { person } = data;
  return person === null || typeof person === "string" ? { person } : null;
}

/** Joins the other tabs until the result is called. */
export function onPersonChange(listener: (person: string | null) => void): () => void {
  const joined = new BroadcastChannel("zettel");
  joined.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
    const message = readMessage(data);
    if (message !== null) listener(message.person);
  });
  channel = joined;
  return () => {
    joined.close();
    if (channel === joined) channel = null;
  };
}
