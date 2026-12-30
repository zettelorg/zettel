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
   true for a group of admins (section 4): its members need access too. **Put everybody who may use Zettel in this one group,** whatever
   other groups they are in: without it, a rule cannot take access away from everyone (section 5).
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

**The desktop app needs no setting in authentik.** It signs people in through the browser of their system, where their passkeys
are, and the browser comes back to the same redirect address as for itself. Zettel then asks in the browser whether to let the
app in. [desktop.md](desktop.md#sign-in-with-a-provider) says what people see, and what stays in the window of the app.

## 4. Optional

| To                                                                   | Set                                                                                                                 |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| let everyone who may open the app have an account, without an invite | `ZETTEL_OIDC_NEW_ACCOUNTS=anyone`                                                                                   |
| put them into a workspace, and take them out again                   | `ZETTEL_OIDC_WORKSPACES=family=smith-family:member:follow` (authentik group, workspace address, role, and `follow`) |
| put them into a group of a workspace                                 | `ZETTEL_OIDC_GROUPS=parents=smith-family:Parents` (authentik group, workspace address, group there)                 |
| let only server admins make workspaces                               | `ZETTEL_NEW_WORKSPACES=admins`                                                                                      |
| make a group server admins                                           | `ZETTEL_OIDC_ADMIN_GROUP=zettel-admins`                                                                             |
| skip Zettel's sign-in page                                           | `ZETTEL_OIDC_AUTO_REDIRECT=true`                                                                                    |
| allow passwords for server admins only                               | `ZETTEL_PASSWORD_SIGN_IN=admins`                                                                                    |

Somebody new whom no group puts into a workspace can make one of their own on the first page they see, unless
[`ZETTEL_NEW_WORKSPACES`](configuration.md#zettel_new_workspaces) is `admins`. Somebody whom a rule made only a guest cannot. Make the workspaces
that your rules name yourself: nobody but a server admin can take their addresses.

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

**Names** follow authentik at each sign-in, until someone changes theirs in Zettel. Whoever made their account in Zettel and connected it later
keeps the name from there, unless it is the same. So does an account that authentik made before Zettel followed names, if its name has changed
in authentik since: Zettel cannot tell who changed it.

### Rules for groups

Separate several rules with a comma. `*` in the place of the group is everyone who signs in. Names are compared letter by letter:
`Family` is not `family`.

**Rules for a workspace** (`ZETTEL_OIDC_WORKSPACES`)

- **Without `:follow`** a rule lets people in who are not in the workspace. That is all: it removes nobody and never changes a role, also not that of
  somebody who was an admin by the rule and stepped down.
- **With `:follow`** it also takes back what it gave. When someone who is no longer in the group signs in, they are removed from the workspace as if
  an admin had done it: their API tokens for it stop working, their invites too, pages that were shared with them alone are shared
  with them no more, and what is open on any of their devices closes at once. If they come back to the group, they are let in again, but what was
  shared with them by hand is not given back, and neither are the pages of their private space: an admin finds those under **Pages without an owner** in
  the settings of the workspace. While someone is in the group, the rule gives them its role at each sign-in, if theirs is lower.
- **If several rules fit someone who is let in,** the highest role counts. Whoever leaves the group with the higher role keeps what the other one
  gives.
- **What someone in the workspace gave by hand stays.** That is everybody who was there before the rules or before Zettel could follow them, who was
  invited, or who was given another role by an admin of the workspace: from then on the rules leave them alone. To let a rule decide about them,
  remove them from the workspace, and the rule lets them in at their next sign-in. **That costs them** their API tokens, what was shared with them by hand
  and their private pages, as above. The audit log says who came in by a rule. No rule removes an owner.
- **If you delete a rule,** what it gave stays, until someone in the workspace takes it away or another rule with `:follow` lets the same person in. To take
  it away, empty the group first and wait until its people have signed in.

**Rules for a group of a workspace** (`ZETTEL_OIDC_GROUPS`)

- Make the group in Zettel first, with exactly that name. A rule puts members of the workspace into it who are in the group at authentik, and takes them out
  when they sign in and are not in it any more. It lets nobody into the workspace.
- **Whoever was in the group by hand before the rule stays in it,** whatever their groups at authentik are. The rule never takes them out. The page of the
  group shows who that is: "put in by hand before". Take those out once who should be there only by the rule.
- From then on nobody can be put in by hand, and the group cannot be renamed or deleted. An admin can take anybody out.
- **Several rules may fill one group.** A person stays for as long as any of them gives them the place. If you delete one of them, whoever has the place by
  no other leaves it at their next sign-in. If you delete the last one, everybody who is in the group stays, and it is changed by hand again.

**When a group gets a new name at authentik,** have both names in the rules for a while, before you rename it:
`old=smith-family:member:follow, new=smith-family:member:follow`. Settings count after a restart, and whoever signs in between with a group that no rule
names loses their place. Take the old one out when everybody has signed in.

The workspace's audit log names the rule for everything that one did. **Server admin → Single sign-on** shows the rules as Zettel
understands them, and Zettel's log says if one names a workspace or a group that there is not.

## 5. How to take access away

Begin at authentik: take the person out of the group of the rule, and **leave them in the common group** of everybody who may use Zettel
(section 1, step 4). That is enough for what a rule with `:follow` or a rule for a group gave, when they next sign in with authentik. To have it at
once, go on in Zettel:

| To take away at once                 | Do in Zettel, after that                                    |
| ------------------------------------ | ----------------------------------------------------------- |
| a workspace that any rule gave       | remove them from the workspace                              |
| a place in a group that a rule fills | take them out of the group: **Groups → Members → Take out** |
| what somebody gave by hand           | remove them, or take them out of the group.                 |
| everything                           | **disable the account** under Server admin → Users          |

**Workspaces that somebody made themselves stay theirs,** whatever you take away, and whoever was let in as more than a guest can go on making them. Whoever should have neither
gets their account disabled. **Server admin → Workspaces** shows who made which, and deletes one.

**In this order.** Whoever is still in the group at authentik is let in again at their next sign-in, into the workspace and into the group. The same goes for
a sign-in that they had begun before you changed the group: it may still have the old groups for up to 10 minutes, or 11 if it is for the desktop app. Look once more after that, or
disable the account.

**Somebody who leaves their only group keeps what they have.** authentik then names no group at all. That is also what a mistake in its settings
looks like, for everybody at once, so Zettel takes nothing away and writes a line to its log. This is a safety net, and there is no setting for it.
It is why everybody needs the common group: then a list without the group of a rule is never empty. Taking somebody out of the common group as well
does **not** take anything away in Zettel. It only keeps them from signing in with authentik, and so from being looked at. Disable the
account for that.

**Whoever signs in with a password is not looked at.** While `ZETTEL_PASSWORD_SIGN_IN` is `everyone`, nothing makes somebody with a password go through
authentik again. Set it to `admins`, or do the second step in Zettel. A password reset ends the connection and
takes nothing else away. When someone connects their account by typing their password at the sign-in page, that sign-in does not look at their groups
yet, and the next one does.

**Whoever disconnects their account** (Security, _Disconnect_) loses all that rules gave at that moment, because no rule would ever look at them again:
workspaces, places in groups and the role of a server admin. The question says so before. Someone who would leave a workspace without an owner has
to make somebody else an owner first.

Zettel treats a list that is empty, a list that is missing and something that is no list of names in the same way, and all of them are tested. Not
tried with authentik itself is which of them it sends for somebody without a group.

## 6. What authentik does not do for you

- **Groups are read only when someone signs in through authentik.** Someone who is taken out of a group keeps everything until then: the
  admin role and their workspaces, in all sessions, for 7 days at most (`ZETTEL_OIDC_SESSION_DAYS`) if authentik is the only way in. Whoever also
  has **a password** can go on for as long as they like without authentik, and **API tokens** go on as well. So with rules that take
  something away, set `ZETTEL_PASSWORD_SIGN_IN=admins`. Section 5 says how to take something away at once.
- **Someone who is in no group at all loses nothing** but the role of a server admin: see section 5.
- **With a rule for `*`,** which is everyone, there is no group to leave: only disabling the account, or changing
  the rule and restarting, keeps someone out.
- **Deactivating someone ends only the sessions that began at authentik**, within seconds. It does **not** end sessions that
  began with a password, it does **not** stop them signing in with a password (unless passwords are for admins only), and it does
  **not** stop their API tokens. **If someone leaves, disable the account in Zettel too.** That ends all of it.
  authentik tells a deactivated person "Invalid password", even if it is right.
- **Signing out of Zettel does not sign out of authentik.** On a shared computer, the next person who chooses authentik is signed in as
  the one before. Use the link to sign out there as well, which Zettel shows after signing out. From the desktop app it is the browser of
  the computer that authentik still knows them in.
- **While authentik is down,** open sessions and passwords go on working. The sign-in page says that authentik does not answer. For
  the first ten seconds the button may still lead to an error page: go back to `https://notes.example.org/login?password`.

## 7. When an account was broken into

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

## 8. When something changes or goes wrong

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
