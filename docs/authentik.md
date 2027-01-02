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
   | Grant Types                          | _Authorization Code_ and _Refresh Token_, you can clear the others                                      |
   | Redirect URIs/Origins                | _Add entry_, then _Strict_, _Authorization_, `https://notes.example.org/api/auth/sso/oidc/callback`     |
   | Logout URI                           | `https://notes.example.org/api/auth/sso/oidc/logout`                                                    |
   | Logout Method (appears with the URI) | _Back-channel_                                                                                          |
   | **Signing Key**                      | `authentik Self-signed Certificate`, or another one. **Never empty:** Zettel refuses to work without it |

   Under _Advanced protocol settings_, move `authentik default OAuth Mapping: OpenID 'offline_access'` to the selected **Scopes**, beside
   `openid`, `email` and `profile`. With it Zettel can ask authentik about people again, so that whoever leaves a group or is deactivated loses
   their access within minutes (section 6). Leave everything else as it is: no _Encryption Key_, _Subject Mode_ "hashed ID", and a different
   issuer for each provider. Changing the subject mode later breaks every link. _Refresh Token validity_ is 30 days, and must not be less than a day.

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
# So that changes in authentik count within minutes: section 6.
ZETTEL_OIDC_SCOPES=openid profile email offline_access
# Seals what Zettel asks authentik with. Make one with: openssl rand -hex 32
ZETTEL_SECRET_KEY=…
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

In this section, "when they sign in" also means the few minutes after a change in authentik, if Zettel asks again (section 6).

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
  remove them from the workspace, and the rule lets them in again when it looks at them next. **That costs them** their API tokens, what was shared with them by hand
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
  no other leaves it when they are looked at next. If you delete the last one, everybody who is in the group stays, and it is changed by hand again.

**When a group gets a new name at authentik,** have both names in the rules for a while, before you rename it:
`old=smith-family:member:follow, new=smith-family:member:follow`. Settings count after a restart, and whoever is looked at in between with a group that no
rule names loses their place. Take the old one out when everybody has been looked at.

The workspace's audit log names the rule for everything that one did, and the audit log of the server has the same for all workspaces. **Server admin → Single sign-on** shows
the rules as Zettel understands them, and Zettel's log says if one names a workspace or a group that there is not.

### Rules without a restart

Server admins can set the same two kinds of rules under **Server admin → Single sign-on → Rules set here**, beside those of the settings:

- **Before a rule counts, you see what it would do:** who joins, who gets another role, and first of all who loses something. That goes by the groups that authentik named last for each
  person. If something has changed since by the time you say yes, nothing is done, and you look again.
- **What you saw happens as you say yes, and nothing else does.** Zettel does it, looks at what has changed, and takes all of it back if that is anything other than what it showed. Then it asks
  authentik about everybody again, and what is newer there counts within minutes. Whoever it cannot ask about is looked at when they next sign in.
- **One rule changes 500 things at most at once.** For more, set it in the settings: there it counts for each person when Zettel looks at them.
- **A rule can make its workspace.** Enter a name for it, and you own it. So a new team needs one group in authentik and one rule here.
- **The settings count first.** If both have a rule for the same group and place, that of the settings counts, and the page says so.
- **Only server admins set rules**, and a rule can let anybody into any workspace, themselves too. The people in the workspace see that among its members, and its audit log
  names the rule. A server admin could get into any account before, with a reset link.
- Who becomes a server admin by a group, and who gets an account at all, is for the settings alone.

## 5. How to take access away

**In authentik, and nowhere else,** if Zettel asks again (section 6):

| To take away                                                   | Do in authentik                       | In Zettel, that ends                                               |
| -------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------ |
| what a rule with `:follow`, or a rule for a group, gave        | take them out of the group            | their place, and the pages that they have open, within minutes     |
| the role of a server admin that `ZETTEL_OIDC_ADMIN_GROUP` gave | take them out of the group            | the role, within minutes                                           |
| everything                                                     | deactivate them (_Directory → Users_) | every session, their API tokens and their password, within minutes |

**Leave them in the common group** of everybody who may use Zettel (section 1, step 4) when you take them out of another one. Somebody who leaves their
only group keeps what they have. authentik then names no group at all. That is also what a mistake in its settings
looks like, for everybody at once, so Zettel takes nothing away and writes a line to its log. This is a safety net, and there is no setting for it.
Zettel treats a list that is empty, a list that is missing and something that is no list of names in the same way, and all of them are tested. With
[authentik's own list](#authentik-sends-its-people-by-itself-scim) it is known who is in no group at all, and they lose what their last one gave.

**Taking somebody out of the common group alone** keeps them from signing in with authentik, and ends nothing that they have: authentik does not look at who
may open the application when Zettel asks again. Deactivate them, or do it in Zettel. Only with [authentik's own list](#authentik-sends-its-people-by-itself-scim) they are out as well, after its
next full synchronisation.

Some things are still for you to take away in Zettel:

| To take away                         | Do in Zettel                                                                           |
| ------------------------------------ | -------------------------------------------------------------------------------------- |
| what somebody gave by hand           | remove them, or take them out of the group.                                            |
| a workspace that they made           | **Server admin → Workspaces**                                                          |
| anything at once, and not in minutes | the same there, after authentik; or **disable the account** under Server admin → Users |

**In this order,** authentik first. Whoever is still in the group there is let in again. The same goes for
a sign-in that they had begun before you changed the group: it may still have the old groups for up to 10 minutes, or 11 if it is for the desktop app. The next time Zettel asks puts that right.

**Workspaces that somebody made themselves stay theirs,** whatever you take away, and whoever was let in as more than a guest can go on making them. Whoever should have neither
gets their account disabled.

**Whoever disconnects their account** (Security, _Disconnect_) loses all that rules gave at that moment, because no rule would ever look at them again:
workspaces, places in groups and the role of a server admin. The question says so before. Someone who would leave a workspace without an owner has
to make somebody else an owner first.

## 6. How changes in authentik reach Zettel

With the scope `offline_access` (section 1) and a `ZETTEL_SECRET_KEY` (section 2), authentik gives Zettel a refresh token with each sign-in. With it Zettel
asks about everybody who is signed in or has an API token every 5 minutes, and about everybody else every 45, also if nobody touches anything:

- **Groups, the name and the role of a server admin** then are as after a new sign-in, in every session that is open.
- **Whoever was deactivated** has their account disabled: every session ends, whatever it began with, their API tokens stop, and what they have
  open closes. Their password does not let them in any more. Their pages, roles and places stay as they are. The public links
  that they keep rest: they open nothing until their keeper is back, or somebody else with full access to the page keeps them. The sessions that began at authentik end within seconds, because authentik says so by itself.
- **When authentik lets them in again,** signing in there enables the account, and everything is there, public links and API tokens too. An account that an admin of Zettel
  disabled stays disabled, and its public links end for good. So do that as well for somebody who will not come back.

**Turn it on for a server that runs already.** At authentik's provider, add the grant type _Refresh Token_ and the scope `offline_access` (section 1). An earlier version of
this guide said that the grant type can be cleared, and without it authentik refuses to say anything. In Zettel, add `offline_access` to `ZETTEL_OIDC_SCOPES` and set a
`ZETTEL_SECRET_KEY` (section 2). Restart Zettel, and have everybody sign in with authentik once more. **Server admin → Single sign-on** says
under _Changes at authentik_ about how many people it asks, and lists those about whom it cannot ask yet. Without all of this Zettel works as before: groups are read only when
somebody signs in through authentik, and a deactivated person keeps API tokens and sessions that began with a password, until you disable the account in Zettel. Whoever leaves a group
and signs in with a password keeps what the group gave them for as long as they like, and their API tokens go on as well. So with rules that take something away, set
`ZETTEL_PASSWORD_SIGN_IN=admins`, and to take something away at once, do it in Zettel too: remove them from the workspace, or take them out of the group there. With the list
that authentik sends by itself ([below](#authentik-sends-its-people-by-itself-scim)) none of this has to be set up, and who is deactivated or leaves a group there loses it all the same.

**What Zettel does when it is not certain.** authentik gives the same answer for somebody who was deactivated, for a token that is too old, for one that was used
before, and while the grant type _Refresh Token_ is missing at its provider. So Zettel disables nobody because of one such answer:

- It asks about the same person once more, a minute later. In between, one of two things has to show that it is about them:
  - **authentik has said that a session of theirs is over,** and had still taken their token within the hour before. It ends every session of somebody whom you deactivate or
    delete, and says so at the _Logout URI_ (section 1). It says the same when they sign out, but then it goes on taking the token.
  - **authentik still knows somebody else** who had signed in before that person did. If the person's token was older than an hour, it has to take one that was at least as old.
- So if it refuses everybody, nothing happens to anybody, however long that lasts, and it never counts against somebody what happens to the others. The one exception is somebody who
  signs out of authentik in the very minutes in which it begins to refuse: that looks the same, and they are back when it is well again.
- **For some nobody can tell,** and nothing happens to them: whoever has no session at authentik any more, if nobody else had signed in before them. After you have
  deactivated somebody, look at the page above. If they are on its list, disable their account by hand.
- When you set authentik's provider up anew, everybody has to sign in once more before they can be asked about. Nothing happens to them until then.
- If authentik is away, or answers with something else, nothing happens. Zettel asks less and less often, up to once a minute, and the page above says why.
- If Zettel was stopped in the middle of a question, was off for more than two minutes, or runs on a database that was put back, a refusal may be about a token that was used already. Then it
  leaves the person alone, and lists them on that page until they sign in again. **Look at that list after such a thing,** and disable by hand who is gone.
  [backup.md](backup.md#people-who-are-gone) says more.
- **The last server admin keeps their account,** and only loses the sessions that began at authentik. So a mistake there never locks everybody out.
- Should an account be disabled by mistake all the same, nothing of it is lost. Zettel goes on asking, and enables it as soon as authentik knows the person again, without
  anybody doing anything. If authentik has lost only the token, the person signs in there once. That is so when a backup of authentik was put back, and when somebody deletes
  the token in authentik, as people can do themselves. Changing a password there or signing out everywhere ends no token.

**Not tried with authentik itself:** how it handles refresh tokens was read in the source of authentik 2026.11.1, and Zettel is tested with a provider that does the same.

**Good to know:**

- **authentik keeps each refresh token until it is too old,** used ones as well, and there is a new one for each question. With many people, a _Refresh Token validity_ of
  `days=3` keeps its database small. Whoever Zettel asks about counts as active in authentik.
- **Signing out of Zettel does not sign out of authentik.** On a shared computer, the next person who chooses authentik is signed in as
  the one before. Use the link to sign out there as well, which Zettel shows after signing out. From the desktop app it is the browser of
  the computer that authentik still knows them in.
- **While authentik is down,** open sessions and passwords go on working. The sign-in page says that authentik does not answer. For
  the first ten seconds the button may still lead to an error page: go back to `https://notes.example.org/login?password`.

authentik tells a deactivated person "Invalid password", even if it is right.

### authentik sends its people by itself (SCIM)

authentik can keep a list of its people and groups in Zettel, and send every change of it at once. It is optional, and goes together with everything above. With it:

- **People have their account before they first sign in,** with the workspaces and groups that your rules give, also without `ZETTEL_OIDC_NEW_ACCOUNTS=anyone`. The account has no password:
  only authentik opens it.
- **Whoever is on the list, has connected their account and is deactivated is out with the same request,** in every session, with their password and their API tokens, also if Zettel cannot
  ask about them. An account that nobody has connected goes on: disable it under **Users**. Whoever leaves a group loses
  what it gave a moment later.
- **Whoever may no longer open the application** is off the list with the next full synchronisation, and is suspended then. authentik makes one every four hours, and whenever
  you start one.

**Before you turn it on,** have everybody connect the account that they have here (section 3), above all where `ZETTEL_PASSWORD_SIGN_IN` is `admins`. authentik sends everybody who may open
the application, and Zettel knows an account by its connection alone. Whoever is not connected and has another email address in authentik than in Zettel gets a second, empty account.

- **As long as nobody has signed in to that one,** its owner connects the first as in section 3. Zettel moves the connection, disables the empty one and says so in the audit log. What rules gave is
  in the first one a moment later. What somebody has shared by hand with the empty one has to be shared once more.
- **After they have continued with authentik once, they are in the second one,** and cannot connect the first. Three steps put that right, also where only admins sign in with a password:
  1. Make a reset link for the **second** account (Server admin → Users), and have them use it. That disconnects it, and authentik's list makes no other.
  2. They open `https://notes.example.org/login?password`, and enter the address and the password of the **first** account. Zettel leads them to connect it. Where everybody may sign in with a
     password they connect it under **Security** in the menu of the account. If they have forgotten that password, it takes a reset link for the first one as well.
  3. Disable the second account.

**Turn it on:**

1. In Zettel, **Server admin → Single sign-on → People from authentik → Turn on**. Copy the secret, which is shown this once, and the address.
2. In authentik, **Applications → Providers → Create → SCIM Provider**. The URL is the address, the token is the secret. Leave the mappings as they are, and exclude service accounts.
3. In the application `Zettel`, **Edit → Backchannel Providers**, and choose this provider. Now it sends those people who may open the application, and nobody else.
4. Start its synchronisation, on the page of the provider. Then look at the page in Zettel. It says how many people are on the list, and how many of those who have signed in are **not** on it.

**The subject mode has to be "hashed ID"** (section 1). authentik sends the same name for a person in both ways then, and that is how Zettel knows who it is. An email address connects
nobody. If the page says that the list fits nobody, the two names differ, and nothing on the list does anything to anybody.

| authentik says                                                                   | Zettel                                                                                                                                                                                                                                                                             |
| -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| there is somebody new                                                            | makes an account, if no account has their address. If one has, nothing happens to it: the page lists the person, and whoever owns the account connects it (section 3)                                                                                                              |
| somebody is not active, or was deleted, or may not open the application any more | suspends the account. Nothing of it is deleted, and it is back when authentik has them as active again, with all that their groups gave them: that stays until authentik has said something about those. The last server admin keeps theirs, and loses the sessions from authentik |
| somebody is in a group, or no longer                                             | looks at the rules for them, as after a sign-in. It never makes a server admin, and never takes that away: that is for sign-ins, and for asking again                                                                                                                              |
| their name or address is another one                                             | follows the name, unless they have chosen their own. The address of their account in Zettel stays                                                                                                                                                                                  |

**A large sweep waits for you.** If the list takes something from many people within an hour, the first of them lose it, and the page says who the others are. They keep what they have until
you say there whether they have gone or it is a mistake. That is what a wrong filter in authentik looks like. Three people may be suspended in an hour, or a quarter of those who use an account by the
list if that is more, and as many may lose something because they have left a group. The two are counted apart, and a group does not count if no rule names it or another
one gives them the same. What you see listed is what
happens then, at most 200 people at a time. The answer is for all of them: if the page is wrong about some, put those right in authentik first.

**What Zettel cannot know:**

- **Whether somebody whom authentik sends no more has gone.** When authentik deletes somebody, it says so once. If Zettel is stopped at that moment, or a backup is put back afterwards,
  nobody says it again. The page lists everybody with an account whom authentik last sent more than a day before it last sent somebody, and since when. Nothing happens to them by itself. They
  may have gone, or authentik sends only what changes: that is so with some mappings of your own. Whoever has gone, disable under **Users**.
- **Whether somebody left a group before the list began,** or while they were off it. They keep what it gave until they sign in, until Zettel asks about them, or until you take it away.
- **Why authentik takes somebody out of a group.** If it does not know a person here any more, because a deletion got lost, it takes them out of their groups with its next synchronisation. That
  counts as if they had left.

**When two of them say different things:**

- **What an admin of Zettel does by hand counts more than all of it.** An account that an admin disabled stays disabled. One that an admin enabled stays enabled, also if authentik deletes the
  person, until it has said once more that they are active, and then that they are not.
- **Whoever has disconnected their account, or has used a reset link, gets no second one from the list.** The page lists them, and they connect it again as they did the first time.
- **Somebody who is not active on the list stays out,** also if authentik lets them sign in, or answers that it knows them. They cannot connect an account either.
- **Somebody who is on no list is not gone.** Nothing happens to them because of it.
- **For the groups, whatever authentik said last counts,** by the list, at a sign-in or in an answer. A group that authentik does not send at all takes nothing from anybody.

**The secret** can make accounts, suspend them and say who is in which group, and so let people into the workspaces that your rules name. It opens nothing else: no page, no route of
the API, and it reads nothing but the list itself. It is for this authentik alone: with another `ZETTEL_OIDC_ISSUER` the secret opens nothing, and with
`sso-move-issuer` it goes on, and so does the list. **New secret** replaces it, and the old one can go on working until authentik has used the new one. **Turn off** ends it, and deletes
the list. The accounts stay.

**What it does not do:** Zettel shows no pictures of people, so it takes none. It says nothing back to authentik, and authentik deletes no account in Zettel. If you [delete one](configuration.md#deleting-an-account) whose person is still on the list, the list makes no other for them.

**Not tried with authentik itself:** what it sends was read in its source (2026.11.1), and Zettel is tested with a program that sends the same. The names of the fields in step 2 and 3 can
differ a little.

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
For somebody who is an admin only through an authentik group, signing out there does not stop it. Being deactivated there does, and
leaving the group: within minutes if Zettel asks again (section 6), and otherwise with their next sign-in or after 24 hours.

## 8. When something changes or goes wrong

- **After a password reset** the account has to be connected to authentik again.
- **You are locked out:** open `https://notes.example.org/login?password` as a server admin, or run
  `zettel reset-link <email>` on the server, with a container `docker exec <container> zettel reset-link <email>`.
- **authentik's address or the slug changed:** stop Zettel, set `ZETTEL_OIDC_ISSUER` to the new address, run
  `zettel sso-move-issuer <old issuer> <new issuer>`, and start it again, in this order. [configuration.md](configuration.md#zettel-sso-move-issuer) has the commands, for Kubernetes too. Write both exactly as they are in the settings, with the
  final `/`. Without this, nobody is recognised any more.
- **Nobody can be asked about** (_Changes at authentik_ lists everybody, also those who have signed in since): the scope `offline_access` or the grant type
  _Refresh Token_ is missing at authentik's provider. After that everybody has to sign in once more.
- **`ZETTEL_SECRET_KEY` is another one:** Zettel cannot open what it asks authentik with, and everybody has to sign in once more. Put the old key into
  [`ZETTEL_SECRET_KEY_BEFORE`](configuration.md#zettel_secret_key_before), and nobody has to.
- **authentik says that its SCIM synchronisation fails:** 401 means that the secret is another one, or was replaced. 503 means that Zettel or its
  database was too slow. authentik skips over the person then, and sends them again with the next full synchronisation. A deletion that did not arrive it does not send again: look at the page after a day.
- **Signing in fails:** **Server admin → Single sign-on** and Zettel's log say why. `invalid_client` in the log means that the client ID
  or the secret is wrong. Copy both again from the provider's page, as in step 5 of section 1.
- **Signing out of authentik does not sign you out of Zettel:** the _Logout URI_ is missing, or authentik cannot reach it or does not trust
  its certificate. The log of authentik's worker has the reason, next to `send_backchannel_logout_request`.
