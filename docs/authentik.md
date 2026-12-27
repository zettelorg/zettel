# Sign in with authentik

Checked against authentik 2026.11.1. Replace `notes.example.org` with Zettel's address and
`auth.example.org` with authentik's.

## 1. In authentik

**Admin interface → Applications → Applications → New Application.**

1. **Application:** name `Zettel`, slug `zettel`. Under _UI Settings_ you can set the launch URL to
   `https://notes.example.org/login?with=oidc`, so that opening Zettel from authentik signs you in.
2. **Choose a Provider:** _OAuth2/OpenID Provider_.
3. **Configure Provider:**

   | Field                                | Value                                                                                                   |
   | ------------------------------------ | ------------------------------------------------------------------------------------------------------- |
   | Authorization Flow                   | `default-provider-authorization-implicit-consent`                                                       |
   | Client Type                          | _Confidential_                                                                                          |
   | Client ID, Client Secret             | leave them, and **do not copy them yet**: authentik makes new ones when you fill in the Logout URI      |
   | Grant Types                          | only _Authorization Code_ is needed, you can clear the others                                           |
   | Redirect URIs/Origins                | _Add entry_, then _Strict_, _Authorization_, `https://notes.example.org/api/auth/sso/oidc/callback`     |
   | Logout URI                           | `https://notes.example.org/api/auth/sso/oidc/logout`                                                    |
   | Logout Method (appears with the URI) | _Back-channel_                                                                                          |
   | **Signing Key**                      | `authentik Self-signed Certificate`, or another one. **Never empty:** Zettel refuses to work without it |

   Under _Advanced protocol settings_ leave everything as it is: scopes `openid`, `email` and `profile`, no _Encryption
   Key_, _Subject Mode_ "hashed ID", and a different issuer for each provider. Changing the subject mode later
   breaks every link.

4. **Configure Bindings:** _Bind existing policy/group/user → Group_, and choose the group that may use Zettel. Without a binding,
   everyone in authentik may. Anybody else gets authentik's own page, "Permission denied", and never comes back to Zettel. That is also
   true for a group of admins (section 4): its members need access too.
5. **Review and Submit Application:** _Create Application_, then _View Provider_. This page has what section 2 asks for: the
   _Client ID_ and the _OpenID Configuration Issuer_. The secret is under _Edit_: press _Modify_ next to _Client Secret_, copy it and
   leave with _Cancel_.

## 2. In Zettel

```sh
ZETTEL_PUBLIC_URL=https://notes.example.org
# The "OpenID Configuration Issuer". The final / matters.
ZETTEL_OIDC_ISSUER=https://auth.example.org/application/o/zettel/
ZETTEL_OIDC_CLIENT_ID=…
# Or the secret itself in ZETTEL_OIDC_CLIENT_SECRET.
ZETTEL_OIDC_CLIENT_SECRET_FILE=/run/secrets/zettel-oidc
ZETTEL_OIDC_NAME=authentik
```

The secret file must be readable for the user that Zettel runs as, which is 65532 in the container image. Otherwise Zettel does not start
and says "Permission denied".

**Zettel must be served over HTTPS.** With an issuer set and a plain `http://` public URL it does not start, except on `localhost`.
Name the proxy that does it in `ZETTEL_TRUSTED_PROXIES`, for example `172.18.0.0/16`. Otherwise all visitors count as one,
and one who tries too often keeps the rest from signing in.

**A server on the open internet belongs behind a proxy or a firewall** that limits connections: a few addresses that keep reconnecting
can otherwise use up all that Zettel accepts.

Zettel must reach `auth.example.org` from inside its container, and authentik must reach
`notes.example.org`. With a private certificate authority **both** must trust it:

- Zettel: point `SSL_CERT_FILE` at a file with its certificate.
- authentik, server and worker: point `REQUESTS_CA_BUNDLE` at such a file. It replaces the public authorities, so add them to the file if
  authentik also needs those. `SSL_CERT_FILE` has no effect there.

If authentik cannot reach Zettel, **everything seems to work, but nobody is signed out of Zettel** when they sign out of authentik or are
deactivated there. Only the log of authentik's worker says so. So try it once you are connected (section 3): sign in to Zettel through
authentik, sign out of authentik, and reload Zettel. It must ask you to sign in.

## 3. Connect your own account

Set Zettel up with its setup link first, with a password. Keep it: it is the way in when authentik is down.
Then open the menu of your account, at the top right, choose **Security**, and press **Connect** under _Sign-in methods_. authentik
asks for your password again, and Zettel shows which address it is about to connect. Signing in with authentik before that does not
work: Zettel says that the email is taken, or, if the two addresses differ, that you need an invite. This is on purpose: Zettel never
trusts an email address to find an account, and there is no setting for it.

**Server admin → Single sign-on**, in the same menu, shows whether authentik answers and, if not, why. It cannot check the client secret:
only a sign-in does.

## 4. Optional

| To                                                                   | Set                                                                                            |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| let everyone who may open the app have an account, without an invite | `ZETTEL_OIDC_NEW_ACCOUNTS=anyone`                                                              |
| put them into a workspace                                            | `ZETTEL_OIDC_WORKSPACES=family=smith-family:member` (authentik group, workspace address, role) |
| let only server admins make workspaces                               | `ZETTEL_NEW_WORKSPACES=admins`                                                                 |
| make a group server admins                                           | `ZETTEL_OIDC_ADMIN_GROUP=zettel-admins`                                                        |
| skip Zettel's sign-in page                                           | `ZETTEL_OIDC_AUTO_REDIRECT=true`                                                               |
| allow passwords for server admins only                               | `ZETTEL_PASSWORD_SIGN_IN=admins`                                                               |

Somebody new whom no group puts into a workspace can make one of their own on the first page they see, unless
[`ZETTEL_NEW_WORKSPACES`](configuration.md#zettel_new_workspaces) is `admins`. Make the workspaces that `ZETTEL_OIDC_WORKSPACES` names yourself: nobody but a server admin can take their addresses.

[configuration.md](configuration.md#single-sign-on) has every variable, with what it can be and what Zettel says when it is wrong.

The admin group counts only while someone is signed in **through authentik**. Signed in with a password, they are an ordinary user, unless
somebody also made them an admin in Zettel.

Before you switch to `admins`, look at **Server admin → Single sign-on**: it lists everyone who has not connected authentik yet. They are not
locked out: they continue with authentik, and Zettel asks for their password once and leads them to connect. Somebody whose email address in
authentik is another one opens `https://notes.example.org/login?password` instead, before anything else: with
`ZETTEL_OIDC_NEW_ACCOUNTS=anyone` they would get a second account. Password sessions of everyone but admins end at the restart.

With `admins` the sign-in page shows no password form and does not mention one. Server admins open
`https://notes.example.org/login?password`: write that address down. If the session of an admin ends while they have a page open, the dialog
that asks them to sign in again takes their password, and what they have not saved stays. For everyone else it has only authentik.

## 5. What authentik does not do for you

- **Groups are read only when someone signs in through authentik.** Taking someone out of the admin group does not end the session
  they have: they stay an admin in it until they next sign in, for 7 days at most (`ZETTEL_OIDC_SESSION_DAYS`). To end it at once,
  disable the account in Zettel, or remove the admin role there after you have changed the group.
- **Leaving a group never removes anyone from a workspace.** Remove them in Zettel yourself, and **take them out of the group
  first**. Otherwise the group brings them back the next time they sign in, and nobody is told; the workspace's audit log says that they
  joined through a group. With a rule for `*`, which is everyone, there is no group to leave: only disabling the account, or changing
  the rule and restarting, keeps them out.
- **Deactivating someone ends only the sessions that began at authentik**, within seconds. It does **not** end sessions that
  began with a password, it does **not** stop them signing in with a password (unless passwords are for admins only), and it does
  **not** stop their API tokens. **If someone leaves, disable the account in Zettel too.** That ends all of it.
  authentik tells a deactivated person "Invalid password", even if it is right.
- **Signing out of Zettel does not sign out of authentik.** On a shared computer, the next person who chooses authentik is signed in as
  the one before. Use the link to sign out there as well, which Zettel shows after signing out.
- **While authentik is down,** open sessions and passwords go on working. The sign-in page says that authentik does not answer. For
  the first ten seconds the button may still lead to an error page: go back to `https://notes.example.org/login?password`.

## 6. When an account was broken into

An intruder who was signed in may have connected **their own** authentik account. That connection survives a new password, the end of the
admin role and disabling the account: once the account is enabled, they sign in with it again. Only a **password reset** removes
it, or _Disconnect_ under Security in the menu of the account. So:

1. **Disable** the account. That ends every session and stops its API tokens at once.
2. Make a **reset link** (Server admin → Users) and give it to the person. They choose a new password. This removes every
   connection, API token, open invite and reset link that was made with the account. It stays disabled.
3. **Enable** it. In this order there is no moment in which the old password works.
4. If it was a server admin, read **Server admin → Audit log** from that time on: admins, accounts and members that the intruder let in
   stay until you remove them.

A reset link that an admin made for somebody else stops working when the admin's role is taken away or their account is disabled in Zettel.
For somebody who is an admin only through an authentik group, signing out there, being deactivated there or leaving the group does not
stop it at once: it ends with their next sign-in, or after 24 hours.

## 7. When something changes or goes wrong

- **After a password reset** the account has to be connected to authentik again.
- **You are locked out:** open `https://notes.example.org/login?password` as a server admin, or run
  `zettel reset-link <email>` on the server, with a container `docker exec <container> zettel reset-link <email>`.
- **authentik's address or the slug changed:** stop Zettel, set `ZETTEL_OIDC_ISSUER` to the new address, run
  `zettel sso-move-issuer <old issuer> <new issuer>`, and start it again. Write both exactly as they are in the settings, with the
  final `/`. Without this, nobody is recognised any more.
- **Signing in fails:** **Server admin → Single sign-on** and Zettel's log say why. `invalid_client` in the log means that the client ID
  or the secret is wrong. Copy both again from the provider's page, as in step 5 of section 1.
- **Signing out of authentik does not sign you out of Zettel:** the _Logout URI_ is missing, or authentik cannot reach it or does not trust
  its certificate. The log of authentik's worker has the reason, next to `send_backchannel_logout_request`.
