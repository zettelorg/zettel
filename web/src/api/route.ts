/** What a route takes and answers with. `null` is "none"; a 204 answers with `null`. */
export interface RouteShape {
  path: object | null;
  query: object | null;
  body: object | null;
  response: unknown;
}

/** A table of routes: `{ "GET /api/pages/{page_id}": RouteShape, … }`. */
export type RouteTable<Routes> = { [Route in keyof Routes]: RouteShape };

/**
 * The routes that send and answer with JSON. For the others, which take or give the bytes of a file,
 * `request` is not made.
 */
export type JsonRoutes<Routes extends RouteTable<Routes>> = {
  [
    Route in keyof Routes as Routes[Route]["body"] extends Blob
      ? never
      : Routes[Route]["response"] extends Blob
        ? never
        : Route
  ]: Routes[Route];
};

type InputPart = "path" | "query" | "body";

/** Exactly the parts of the route that are not `null`: `{}` for a route that takes nothing. */
export type RouteInput<Route extends RouteShape> = {
  [Part in InputPart as Route[Part] extends null ? never : Part]: Route[Part];
} & { [Part in InputPart as Route[Part] extends null ? Part : never]?: never };

/** What is left of a `RouteInput` once it no longer matters which route it is for. */
export interface AnyInput {
  path?: object | null;
  query?: object | null;
  body?: object | null;
}

/** The value of a path parameter, as one segment that cannot change the rest of the path. */
function segment(name: string, value: unknown): string {
  const text = typeof value === "string" ? value : "";
  // A browser resolves "." and ".." even when they are percent-encoded.
  if (["", ".", ".."].includes(text)) throw new Error(`no usable value for {${name}}`);
  return encodeURIComponent(text);
}

function queryString(query: object): string {
  return Object.entries(query)
    .filter(([, value]) => value !== null)
    .map(([name, value]: [string, unknown]) => {
      const items: unknown[] = Array.isArray(value) ? value : [value];
      const text = items.map((item) => encodeURIComponent(String(item))).join(",");
      return `${encodeURIComponent(name)}=${text}`;
    })
    .join("&");
}

/**
 * The method and address of `"GET /api/pages/{page_id}"`. A `null` query value is left out, and an
 * array becomes `a,b,c`. `path` is the address without its query, for messages.
 */
export function routeUrl(route: string, { path, query }: AnyInput) {
  const [method = "", template = ""] = route.split(" ");
  const values = new Map<string, unknown>(Object.entries(path ?? {}));
  const filled = template.replace(/\{(\w+)\}/g, (_match, name: string) =>
    segment(name, values.get(name)),
  );
  const search = queryString(query ?? {});
  return { method, path: filled, url: search === "" ? filled : `${filled}?${search}` };
}
