# Zettel on the desktop

This is an app for Linux, macOS and Windows that shows the Zettel of your own server in a window of its own. It adds
what a browser tab cannot give: an icon in the tray, a key that opens quick capture from anywhere, notifications of
the system, and a count on the icon.

The app has no notes in it and no server. It is a window for a server that you or somebody you know runs
([install.md](install.md)), and it talks to that server and to nobody else: it sends no statistics, does not look for
updates by itself, and fetches nothing from anybody.

The browser can also install Zettel as an app, without any of this
([install.md](install.md#as-an-app-on-a-phone-or-a-computer)). That is enough for many, and it is the only way on a
phone.

## Install it

The packages are on the page of each [release](https://github.com/zettelorg/zettel/releases/latest). Beside every
package is a file with the same name and `.sha256` at its end, which holds its checksum.

| System  | Package                                          | For                                 |
| ------- | ------------------------------------------------ | ----------------------------------- |
| Linux   | `zettel-desktop-<version>-linux-amd64.deb`       | Debian, Ubuntu and their relatives  |
| Linux   | `zettel-desktop-<version>-linux-x86_64.AppImage` | any other Linux                     |
| Linux   | `zettel-desktop-<version>-linux-arm64.deb`       | the same, on a 64-bit ARM processor |
| Linux   | `zettel-desktop-<version>-linux-arm64.AppImage`  | the same, on a 64-bit ARM processor |
| macOS   | `zettel-desktop-<version>-mac-arm64.dmg`         | a Mac with a processor of Apple     |
| macOS   | `zettel-desktop-<version>-mac-x64.dmg`           | a Mac with a processor of Intel     |
| Windows | `zettel-desktop-<version>-win-x64-setup.exe`     | Windows 10 and 11                   |

To check a package, put its `.sha256` file in the same folder:

```sh
sha256sum --check zettel-desktop-*.sha256          # Linux
shasum --algorithm 256 --check zettel-desktop-*.sha256   # macOS
```

On Windows, `Get-FileHash .\zettel-desktop-<version>-win-x64-setup.exe` prints the checksum, and the first word of the
`.sha256` file is what it has to be.

A checksum shows that the download is whole. It shows nothing more: the `.sha256` file lies beside the package and
comes from the same place, so whoever could put another package there could put its checksum beside it. Only a
signature says who made a package, and the next sections say which packages have one.

### Linux

**The `.deb`:**

```sh
sudo apt install ./zettel-desktop-<version>-linux-amd64.deb
```

It puts the app into `/opt/Zettel`, an entry into the menu of your desktop, and the command `zettel-desktop` where a
shell finds it. `sudo apt remove zettel-desktop` takes it away again.

**The AppImage** is one file that runs where it lies:

```sh
chmod +x zettel-desktop-<version>-linux-x86_64.AppImage
./zettel-desktop-<version>-linux-x86_64.AppImage
```

Some systems need the package `libfuse2` for any AppImage.

The app never runs without the sandbox of its browser, which is what keeps a page away from your computer. Ubuntu
23.10 and newer do not let a program that is not installed make such a sandbox, so **the AppImage does not start
there** and says why. Use the `.deb` on those systems: it brings the rule that allows it.

Neither package is signed. The packages for ARM are built with the others and have never been started by anybody
before a release.

### macOS

Open the `.dmg` and drag Zettel into Applications.

If the app is signed, it opens like any other. This command says which it is: an unsigned app says
`Signature=adhoc`, and a signed one names who signed it in its first line that begins with `Authority=`.

```sh
codesign --display --verbose=2 /Applications/Zettel.app
```

A package of this project has to name the certificate of this project there, as
`Authority=Developer ID Application:` with the name and the team behind it. **There is no such certificate yet**, so no
package of a release is signed so far, and an app that names anybody after `Authority=` is not from here. The name
will stand in this place as soon as there is one.

An **unsigned** app was not shown to Apple, and macOS refuses it the first time: "Zettel cannot be opened because
Apple cannot check it". If you trust the release, allow it once:

1. Try to open Zettel, and close the message.
2. Open System Settings, go to Privacy & Security, and scroll down to "Zettel was blocked".
3. Press "Open Anyway", and confirm.

Or, in a terminal: `xattr -d com.apple.quarantine /Applications/Zettel.app`.

What you give up with an unsigned app is the check that nobody has changed it since it was built. The checksum above
does not give that back: it comes from the same page as the package, and shows only that the download is whole.

### Windows

Run the installer. It installs for your account alone and needs no administrator.

The installer is not signed, so Windows shows "Windows protected your PC" the first time. Press "More info" and then
"Run anyway" if you trust the release. The message names no publisher, because there is none that Windows could
check.

## Choose your server

The first start asks for the address of your server, such as `notes.example.org`. The app asks that address whether
it is a Zettel, shows what answered, and remembers it when you press "Use this server".

- An address without `https://` in front is tried with `https`. If the server does not speak it, the app says so:
  type `http://` in front for a server of plain `http`.
- **A server of plain `http`** is taken, with a warning: everything between the app and that server, your password and
  your notes included, can be read and changed by anybody on the networks in between. That is fine on the computer
  itself (`localhost`) and can be acceptable in your own home. It is not on any network that you share.
- An address that is neither `http` nor `https` is refused, and so is one that sends on to another place.
- **A certificate that your computer does not trust** ends it: the app shows no page of such a server and has no
  button to go on anyway. If your server has a certificate of your own authority, add that authority to the system.

The app remembers several servers. "Choose a server…" in the menu of the app and of the tray icon shows the list,
where you open another one or forget one. Each server has its own sign-in: forgetting a server also removes its
cookies and everything that its pages have stored. Quick capture is of the chosen server: its window closes when you
open another server or forget this one.

That list is a page of the app itself, which nothing is expected to keep from its window. If it does not come all the
same, the app loads it twice more by itself, then says that it could not show it, and loads it again whenever you ask
for it: with "Choose a server…", from the tray icon, or by starting the app once more.

A server whose first page sends the window on to another place, as a sign-in in front of the whole server does, is not
shown. The app goes back to the list and says why, and opens no browser. Signing in with a provider works once your
server has shown a page of its own ([below](#sign-in-with-a-provider)).

**Something unsaved.** A page can hold back whoever leaves it, as a page of your server does while a change is not
saved yet. The app then asks "Some changes are not saved yet." before it leaves that page: when you choose a server,
reload, follow a link, or end the app. "Stay" leaves everything as it was.

## Quick capture

Quick capture is a small window that stays on top, for a note that you write down without going to the app. It shows
the screen `/capture` of your server, and [capture.md](capture.md) says what that screen does with a note. It opens

- with **Alt+Shift+N** on Linux and Windows, and **Control+Option+N** on macOS, from any program,
- from the menu of the tray icon,
- and with the command `zettel-desktop --capture`, which hands over to the app that runs already. Only the `.deb` puts
  that name where a shell finds it. Elsewhere, give `--capture` to the program itself: the AppImage file,
  `/Applications/Zettel.app/Contents/MacOS/Zettel` on macOS, or `zettel-desktop.exe` in the folder where Windows
  installed it.

A program cannot always take a key for itself. Another program may have it, and on Linux with Wayland the desktop
decides, and does not say what it decided. So the screen that chooses a server tells you whether the key was taken,
and names the command that works either way. Give that command a key of your choice in the settings of your desktop
if the built-in one does not work.

If the screen cannot be loaded, the app says so and closes that small window alone. The large one stays as it is.

The window closes when the note is saved, and with Escape or "Close". What you had typed and not saved is kept, and
is there the next time. The next note gets a new window.

The screen closes whatever window shows it. Nothing in the app leads to `/capture` in the large window, but a link on
a page of your server can. Then it is the large window that closes: the app stays in the tray, and opening it again
shows your server from its start.

The keys cannot be changed in the app yet.

## The tray icon and the window

Closing the window does not end the app: it stays in the tray, so that quick capture and notifications go on working.
The menu of the tray icon opens the window, opens quick capture, says which server is chosen, and ends the app with
"Quit Zettel".

Some desktops of Linux show no tray icons without an extension, GNOME among them. The key and the command for quick
capture work there all the same, and starting the app a second time shows its window.

## What the app lets a page do

A page of your server runs in the app as it does in a browser, shut off from your computer. The app gives it four
things more than a browser tab has, and nothing else:

- its own version,
- a notification of the system, which opens a page of the same server when you press it,
- the count on the icon, where the system has one (the dock of macOS, some launchers of Linux), and in the text
  that the tray icon shows under the pointer, which is the only place for it on Windows,
- opening an address of `http`, `https` or `mailto` in the browser or mail program of your system.

Only the page of the chosen server itself gets these. A frame inside a page does not, and neither does a page of any
other place, nor a document that your server keeps apart from its pages, as it does with a file or with HTML that
somebody wrote. A page can read no file, start no program, and reach nothing of your computer.

What a page wrote into a notification is shown as text and nothing else. On Linux a notification can carry markup, a
link among it, so the app writes out the signs that would begin one (`&`, `<`, `>`) in the text under the title.

Besides that:

- **Links to other places** open in the browser of your system, never in the app, and only for something that you
  pressed on the page of the window itself: one press or one key, one address. A press is a button of the mouse, a
  finger or a pen that goes down, or a key, and a link opens at the first of them. A page that asks by itself opens
  nothing, and one that asks a hundred times after a press opens one tab. A press that opened nothing is over with
  the next press of the mouse or of a key, wherever in the window that one is, with the next finger on the page,
  and when the window shows another page: no page gets what was pressed on the one before it. A finger inside a
  frame of another site may be a press that the app does not see, and then it ends nothing. A finger that goes
  down on a link and then scrolls the page follows no link. A link to a file, or to anything that is not `http`, `https` or `mailto`, does nothing.
- **A press inside a frame opens nothing.** A frame in a page is another site's, such as the player of a video.
  What you press inside it is the frame's and not the page's, and the app opens no address for it: not a link of
  the player, and not what its scripts ask for. For the same reason a new tab or window opens only at the very
  link that you pressed on the page, because the app is told where a new window is to go and never who asks for
  it. So a player opens no tab in the app, and the block has a link of ours beside it: "Open the link".
- **There is one window for a server.** A link that asks for a new tab or window at a page of your server does
  nothing in the app: the app cannot tell whether your server's page or a frame in it asked, and it asks your
  server for no page that somebody else chose. So Zettel asks for none there: "Open in new tab" in the menu of a
  page is "Open", and Ctrl and Enter in the quick switcher, like a link to a page that you follow in the text,
  show the page in the window you have. The same holds for the link that stands in for the sign-in dialog when a
  session has ended and that dialog cannot be loaded, as after an upgrade of the server: in a browser it is "Sign
  in in a new tab", and the page with what you typed stays. In the app it is "Sign in", and the window goes to
  the sign-in and comes back to the address it was at, without what was typed there and not yet saved.
- **Signing in with a provider** (single sign-on) happens in the browser of your system, and the session ends up in
  the app: the [next section](#sign-in-with-a-provider) says how. A few things at the provider stay in the window, and
  with a server that is older than the app all of them do. The window leaves your server in one way only then: your
  server tells its own page where a sign-in begins, and the next thing that this page does is go there. A frame in the
  page cannot begin that. If the page goes anywhere else first, or moves within itself, or you press anything in the
  window before it has gone, the way is closed again, and the provider's address would open in your browser like any
  other link. A window that ends up at an empty page (`about:blank`), or anywhere else that it may not be, is taken back
  to the start of your server.
- **Whose page it is.** The app shows no address. So while the window is at the provider, its title is "Not your
  Zettel server" followed by the provider's address, whatever the page there calls itself: look at it before you
  type a password. The words come first, so that a long address cannot push them out of the title. A window that
  fills the screen has no title, so a window does not fill the screen there: it stops when it arrives, a page of
  the provider is refused it, and so are you until the window is back at your server. A page of the provider gets
  none of the four things above.
- **Signing out of Zettel in the app** makes the app forget every cookie of that server, and of a provider whose page
  was in the window. What your browser remembers of the provider stays: see
  [Signing out](#signing-out).
- **What a page may ask for:** the whole screen, for a video, while the window shows your server, and writing to
  the clipboard, for "Copy link". Camera,
  microphone, your place, the screen of other programs, devices and everything else are refused without a question.
- **Downloads** are files of your server only.
- **Spelling** is checked on macOS, where the system does it. On Linux and Windows it is off: the browser inside the
  app would fetch its dictionary from Google, and the app asks nobody but your server.
- A server that asks for a name and a password in the browser's own small window (HTTP basic authentication, as some
  reverse proxies do) cannot be used. A sign-in page in front of the server works if it is on the server's own
  address.

## Sign in with a provider

When you press "Continue with …" in the app, the browser of your system opens. That is where your passkeys, your
password manager and a sign-in that you already have at the provider work, on every system and with every package of the
app. It also means that you type nothing for the provider into a window that shows no address.

1. The app says "Go on in your browser". "Open the browser again" is for a tab that you have closed, and "Cancel" goes
   back to the ways to sign in. Going to another page of Zettel, or closing the dialog that asked, is a "Cancel" as well.
2. You sign in at the provider, in the browser.
3. A page of your Zettel server asks: "Sign in to the Zettel app on this computer as ana@example.org?" It always asks,
   also when the provider knew you already. **Say yes only if you have just pressed the button in the app.** Whatever
   runs on your computer can open that page, and it gets nothing without your yes.
4. You press "Sign in". The browser says that you can close the tab, and the app shows your notes.

If you say no, or the provider or your server does not let you in, the app goes back to its sign-in page and says why. If
nothing comes at all, because you closed the browser for example, the app stops waiting after eleven minutes and says that
too. The server gives the whole way ten minutes. A page that says "refused to connect" at `127.0.0.1` means that the app
was no longer waiting: press the button in the app once more.

**Your browser is not signed in to Zettel by this,** and if it is signed in already, as you or as somebody else, that stays
as it is.

**The same goes for two more things:** confirming who you are, when Zettel asks for that before a change to your account,
and connecting your account to the provider under _Security_. For the second one the browser only says who you are at the
provider. The app then shows you both addresses, asks, and connects the account that is signed in in the app.

**What stays in the window of the app:**

- **Accepting an invite** through the provider. A link to an invite opens in your browser anyway, and once you have joined
  there, you sign in to the app.
- **Connecting an account by its password** at the sign-in page, on a server where only admins sign in with a password.
- **Everything, with a server that is older** than this way of signing in. The app needs no setting for it: the page of
  the server says what it can do. An older app works with a newer server in the same way.

A passkey may not work there. If your provider accepts nothing else, do that step once in your browser, at the address of
your server.

A server that sends people to the provider without a click (`ZETTEL_OIDC_AUTO_REDIRECT`) does not do so in the app: a
browser opens for something that you pressed, and for nothing else.

### Signing out

Signing out of Zettel in the app ends the session of the app. The provider may still know you **in your browser**, and then
its button signs you in again without asking who you are, after your yes. On a computer that other people use, press "Sign
out of … too", which opens the provider's page for that in your browser. When your session at the provider ends, or
somebody deactivates you there, the session of the app ends as well.

### How it is kept safe

For whoever wants to know, and for whoever reviews it. It follows [RFC 8252](https://www.rfc-editor.org/rfc/rfc8252).

- The app makes a secret and keeps it. The browser gets its hash (PKCE, `S256`), a second random value, and the number of a
  port. None of the three lets anybody in, so it does no harm that other programs can see the address that a browser is
  opened with.
- The app listens on `127.0.0.1` only, on a port that your system chooses, from the press until the answer, and for one
  answer. It ignores whatever comes without the random value of this sign-in.
- After your yes the server gives the browser a code for the app. The code is random, works once and for one minute, is
  stored only as a hash, and is worth nothing without the secret that the app has kept.
- The server writes the address of the app itself, `127.0.0.1` and the port, and takes no address from anybody. Nobody can
  ask it how a sign-in stands, or for a code that somebody else was given.
- There is no session before the app brings the code. A code that nobody brings leaves none behind.
- The app sends the code with the cookies that it has for your server, and the server puts the new one there. No page and
  no code of the app sees it.

What it does not keep out is a program that runs as you and that you say yes to. On a computer with several accounts,
another user may see the address that your browser was opened with, and could bring the app a code of their own before you
do: you would then be signed in as them. The name of the account is at the top right of the app.

## Updates

The app does not update itself and does not look for updates. Its version is in its menu and on the screen that
chooses a server, and "Look for a newer version…" opens the page of the newest release in your browser. To update,
install the newer package over the old one. Your servers and sign-ins stay.

A new version of the server needs no new app: the app shows whatever your server sends. For signing in through your
browser both have to know it.

## What it stores, and where

| System  | Folder                                  |
| ------- | --------------------------------------- |
| Linux   | `~/.config/Zettel/`                     |
| macOS   | `~/Library/Application Support/Zettel/` |
| Windows | `%APPDATA%\Zettel\`                     |

In it are

- `servers.json`: the addresses of the servers that you chose, and which one opens at the start. No password is in
  it.
- for each server, what a browser keeps for a site: the cookie of your session, which is what keeps you signed in,
  and a cache. The cookies are encrypted with a key that the system keeps for you, where it has a place for one. On
  Linux without a keyring they are not.

None of your notes is stored there on purpose, but the cache holds parts of pages that you looked at. Removing the
app leaves this folder. Delete it to remove everything, which also signs you out everywhere in the app.

## For whoever works on it

The app is in `desktop/`, a package of its own. `mise run test:desktop` runs its unit tests,
`mise run test:desktop:app` starts it and drives it against a stand-in server, `mise run test:desktop:server` against
a real one in the container image, and `mise run build:desktop` builds the packages for your system into
`desktop/release/`, installs one and starts it once. On Linux the last three run in a container with a screen that
nobody sees, and need Docker. `test:desktop:server` does so on every system. For the other two there is no such
container on macOS and Windows, so they open windows, show an icon in the tray and take the key for quick capture on
the desktop they run on. They do that in CI, and on your own machine only if you say so:
`node scripts/run.ts app --here` or `node scripts/run.ts package --here` in `desktop/`.

[ci.md](ci.md) says how the packages of a release are built and signed.
