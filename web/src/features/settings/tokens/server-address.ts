/**
 * Why a service on the internet cannot reach this server, as far as its address tells. Such a
 * service, claude.ai for one, connects from its own computers and not from the person's.
 */
export type Unreachable = "no_https" | "other_port" | "private_name";

/** Whether the address of this server is one that a service on the internet can connect to. */
export type Reach = { from: "internet" } | { from: "here"; why: Unreachable };

const here = (why: Unreachable): Reach => ({ from: "here", why });

/** Names that only mean something inside a home, an office or one computer. */
const privateEndings = [".localhost", ".local", ".lan", ".home", ".internal", ".home.arpa"];

/**
 * The ranges of IPv4 that are not on the internet, as the first number and the span of the
 * second: 10/8, 127/8, 169.254/16, 172.16/12, 192.168/16, and 100.64/10, which carriers and VPNs
 * use.
 */
const privateRanges: readonly (readonly [first: number, from: number, to: number])[] = [
  [10, 0, 255],
  [127, 0, 255],
  [169, 254, 254],
  [172, 16, 31],
  [192, 168, 168],
  [100, 64, 127],
];

function isPrivateV4(host: string): boolean {
  const parts = host.split(".").map(Number);
  const [a = -1, b = -1] = parts;
  if (parts.length !== 4 || parts.some((part) => !Number.isInteger(part))) return false;
  return privateRanges.some(([first, from, to]) => a === first && b >= from && b <= to);
}

function isPrivateName(host: string): boolean {
  // An address in brackets is IPv6. Hardly any of those is meant for the world, and none that a
  // person types into a browser at home.
  if (host.startsWith("[")) return true;
  if (!host.includes(".")) return true;
  return isPrivateV4(host) || privateEndings.some((ending) => host.endsWith(ending));
}

/**
 * Reads an origin such as `https://notes.example.org`. It can only say that an address is
 * certainly not public. One that looks public may still be closed to the world by a firewall.
 */
export function reachOf(origin: string): Reach {
  let address: URL;
  try {
    address = new URL(origin);
  } catch {
    return here("private_name");
  }
  if (address.protocol !== "https:") return here("no_https");
  if (isPrivateName(address.hostname.toLowerCase())) return here("private_name");
  // `port` is empty for 443, the one that these services connect to.
  return address.port === "" ? { from: "internet" } : here("other_port");
}

/**
 * How `ztl login` takes the address of this server. It refuses one without HTTPS, where whoever is
 * on the way reads the token, unless the server is on the same computer or it is told
 * `--insecure-http`. The rule is its own: `refuse_plain_http` in `crates/cli`.
 */
export type ForZtl = "accepted" | "needs_consent";

/** `localhost`, and the addresses that never leave a computer: 127.0.0.0/8 and ::1. */
function isThisComputer(host: string): boolean {
  return host === "localhost" || host === "[::1]" || (host.startsWith("127.") && isPrivateV4(host));
}

export function forZtl(origin: string): ForZtl {
  let address: URL;
  try {
    address = new URL(origin);
  } catch {
    return "needs_consent";
  }
  const safe = address.protocol === "https:" || isThisComputer(address.hostname.toLowerCase());
  return safe ? "accepted" : "needs_consent";
}
