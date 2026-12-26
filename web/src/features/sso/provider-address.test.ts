import { describe, expect, it } from "vitest";

import { ProviderAddress } from "./provider-address";

describe("an address the server names for a provider", () => {
  it.each([
    "https://sso.example.org/application/o/authorize/?client_id=zettel&state=abc",
    "https://192.168.1.5:9443/authorize",
    "http://localhost:9400/authorize?state=abc",
    "http://127.0.0.1:9400/authorize",
    "http://127.8.9.10/authorize",
    "http://[::1]:9400/authorize",
  ])("is followed when it is %s", (raw) => {
    expect(ProviderAddress.read(raw)?.href).toBe(new URL(raw).href);
  });

  it.each([
    "javascript:alert(document.cookie)",
    "JavaScript:alert(1)//https://sso.example.org",
    "data:text/html,<script>alert(1)</script>",
    "vbscript:msgbox(1)",
    "blob:https://sso.example.org/1",
    "file:///etc/passwd",
    "ftp://sso.example.org/",
    // In the clear across a network, where anyone could read the code that comes back.
    "http://sso.example.org/authorize",
    "http://192.168.1.5/authorize",
    "http://localhost.example.org/authorize",
    "http://127.0.0.1.example.org/authorize",
    // Not an address of its own: it would be read as a path of this app.
    "/authorize",
    "//sso.example.org/authorize",
    "sso.example.org/authorize",
    "",
  ])("is refused when it is %s", (raw) => {
    expect(ProviderAddress.read(raw)).toBeNull();
  });
});
