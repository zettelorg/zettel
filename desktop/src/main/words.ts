/**
 * The words of a notification as the system is handed them. A page wrote them, so they reach the system
 * as text and as nothing else.
 *
 * On Linux the text under the title is markup for the service that shows notifications: Electron hands it
 * over as it is, and a service that knows links draws `<a href="file:…">` as one, which a press opens with
 * whatever program the system has for it. So the three signs that begin markup are written as what they
 * stand for there. The title is the summary of the notification, which those services take as plain text,
 * and macOS and Windows take both as text.
 */
import type { Notice } from "../shared/bridge.ts";

const AS_TEXT: Readonly<Record<string, string>> = { "&": "&amp;", "<": "&lt;", ">": "&gt;" };

function plainOn(platform: NodeJS.Platform, text: string): string {
  if (platform !== "linux") return text;
  return text.replaceAll(/[&<>]/g, (sign) => AS_TEXT[sign] ?? "");
}

/** What a notification says. Only `forSystem` makes one, so nothing that a page wrote is shown without it. */
export class Words {
  readonly title: string;
  readonly body: string;

  private constructor(title: string, body: string) {
    this.title = title;
    this.body = body;
  }

  static forSystem(notice: Pick<Notice, "title" | "body">, platform: NodeJS.Platform): Words {
    return new Words(notice.title, plainOn(platform, notice.body));
  }
}
