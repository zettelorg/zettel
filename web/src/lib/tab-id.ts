import { randomUuid } from "./random-uuid";
import { readStored, writeStored } from "./storage";

const NAME = "tab";
let id: string | null = null;

/** Tells this tab from the others of the browser. It is the same one after a reload. */
export function tabId(): string {
  id ??= readStored(NAME, "sessionStorage") ?? randomUuid();
  if (readStored(NAME, "sessionStorage") !== id) writeStored(NAME, id, "sessionStorage");
  return id;
}
