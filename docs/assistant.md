# The assistant

Zettel can use a language model: one that you pay for, such as Claude, or one that runs on your own machine. So far you can connect one, check it and say
who may use it. **It answers no questions yet.**

Nothing is connected at first, and without a connection nothing leaves your server.

## Who decides what

| Who                      | What they decide                                                                              |
| ------------------------ | --------------------------------------------------------------------------------------------- |
| Server admin             | Which providers there are, with which key and which models, and which workspaces may use them |
| Admin of a workspace     | Whether the workspace has the assistant, and which of these models it uses                    |
| Full access to a space   | Whether the assistant may read that space                                                     |
| Owner of a private space | The same for that one, and nobody else can                                                    |
| Everybody                | Whether anything of theirs is sent. Nothing is before they have agreed                        |

**Only a server admin enters an address.** The server connects to it from inside your network, so whoever enters one could have it reach machines that they
cannot reach themselves. For the same reason the admins of a workspace see where the text goes, but not the whole address.

## Connect a provider

1. If the provider asks for a key, give the server a [`ZETTEL_SECRET_KEY`](configuration.md#zettel_secret_key) first and start it again:

   ```sh
   echo "ZETTEL_SECRET_KEY=$(openssl rand -hex 32)" >> .env
   docker compose up -d
   ```

2. As a server admin open **Server admin**, then **Assistant**, and _New connection_
3. Choose the provider, and enter the address, the key, and which workspaces may use it:

   | Provider                              | Address                                                                 | Key    |
   | ------------------------------------- | ----------------------------------------------------------------------- | ------ |
   | Claude                                | `https://api.anthropic.com`                                             | yes    |
   | OpenAI                                | `https://api.openai.com/v1`                                             | yes    |
   | Ollama on another machine at home     | `http://192.168.1.20:11434/v1`                                          | no     |
   | Ollama on the machine with Docker     | `http://host.docker.internal:11434/v1`                                  | no     |
   | Anything else that speaks like OpenAI | what its documentation calls the base URL, mostly with `/v1` at the end | mostly |

4. _Add and check_ saves it and asks the provider which models it has. _Choose models…_ then offers them.
5. _Check_ beside a model tries it: it gets a greeting and a made-up text, which costs a few thousand tokens. Nothing of your notes is sent.

An address without `https` is taken for your own network only. Anywhere else people on the way could read the key and the text.

Your own network is this machine, a private address, a name of one word such as `ollama`, or a name with an ending that no name of the internet has. Most of these
endings are kept from ever being given out: `.home`, `.home.arpa`, `.internal`, `.local`, `.localhost`, `.corp`, `.test`, `.example`, `.invalid`, `.alt` and `.onion`.
`.lan`, `.intranet` and `.localdomain` are not kept like that: nobody has given them out so far. Such a name has to lead to this machine or to a private address, every time the server
connects, or it is refused. A number that you enter is that number and no other.

No address and no name leads to where a cloud gives out the credentials of a machine, or to an address that stands for no machine, such as `0.0.0.0`.

The server judges the address by the same lists as a link that it fetches a preview of, with these differences, because a server admin chose it:

- A name of the internet may lead to a machine in your own network, over `https`.
- Any port will do.
- Neither `ZETTEL_LINK_PREVIEWS_ALLOW` nor `ZETTEL_LINK_PREVIEWS_REFUSE` is asked. The first is not needed. The second keeps links away from an address, and no
  provider.

What follows from that:

- **A private address that is written inside of another one is not your own network.** A network without IPv4 writes `192.168.1.5` as `64:ff9b::192.168.1.5`, and
  there are other such forms (`2002:c0a8:105::1`, `::192.168.1.5`). Only the address that the server connects to counts, so these need `https` like every address
  outside. A connection that was saved with such an address and `http` is shown as outside of the server, and its check says that `http://` is only for the network
  of this server: enter the address again.
- **In a network that has IPv6 alone, a local name needs an address of IPv6.** Such a network makes up an address for a name that has one of IPv4 alone (DNS64), and
  that address is not of your network. The check then says that the name leads out of the network of this server. Give the machine an address of IPv6, or enter a
  name of the internet for it with `https`.
- **A prefix of your own for reaching IPv4.** Inside `64:ff9b::/96` and `64:ff9b:1::/48` the server sees the address of IPv4 and refuses the ones of a cloud. If your
  network uses another prefix, it cannot see that, and `ZETTEL_LINK_PREVIEWS_REFUSE` does not help here. Enter only names there whose owner you trust: whoever
  answers for a name decides where it leads.

The certificate of an `https` address is always checked, and no setting turns that off. For a provider with a certificate of your own making, put that certificate
into the file that `SSL_CERT_FILE` names, beside the ones that are in it.

**Which workspaces may use it:** at first only those that you choose by name. _All that a server admin made_ means every workspace that a server admin made, also
the ones that they make later. A workspace that somebody else made gets a connection only when you choose it by name, and stays what it is if its maker becomes a
server admin afterwards. The list marks those workspaces. So nobody uses a key that you pay for by making a workspace of their own.

In the container `localhost` is the container itself. For a program on the machine around it use `host.docker.internal`, which on Linux needs
`extra_hosts: ["host.docker.internal:host-gateway"]` at the service in `compose.yaml`. Ollama also has to listen for others: set `OLLAMA_HOST=0.0.0.0` for it, and
keep its port away from the internet, because it asks nobody for a password.

**When the check says that the beginning of a long text was gone:** Ollama reads only 4,096 tokens of what it gets unless it is told otherwise, and does not say so.
Set `OLLAMA_CONTEXT_LENGTH=32768` for it, if the memory of the machine is enough for that.

**When it says that the model cannot use tools:** then it cannot look things up in your notes. Choose another one.

## Switch it on in a workspace

An admin of the workspace opens **Settings**, then **Assistant**. Before the switch the page shows which spaces the assistant may read:

- **Team spaces are open** unless somebody has closed them.
- **Private spaces are closed** until their owners open them. Nobody else can, and no log says that they did. Whoever becomes a guest has theirs closed again.

The assistant never reads for somebody what they cannot open themselves. An open space is open for everybody who asks: a page of it is read for each person who
can open that page. So if you open your private space and have shared a page of it with somebody, the assistant reads that page for them as well.

After the switch each member is asked once, and sees where the text goes. Whoever has not agreed sends nothing. If the server admin moves the connection to
another address, everybody is asked again. Guests have no assistant, and whoever becomes a member again after having been a guest is asked again.

The assistant only reads. It is told the title and the text of pages, and the name or the account of nobody: where a page mentions a person, it reads `@Someone`.

If the server admin takes the model or the connection away, or does not let the workspace use it any more, the workspace has no assistant until its admins choose
again. The log of the workspace has a line for each of these, and for a move to another address.

## What a provider gets

- The key of the connection, which it was made for.
- The question, and the text of the pages that the assistant reads for it, once there are answers. So far only the made-up text of a check.
- The name `zettel`. Nothing about the machine that the server runs on, and nobody's name or email address.

What a provider keeps and for how long is between you and them. For a model on your own machine it is up to whoever runs it.

## Where the key is

In the database, sealed with `ZETTEL_SECRET_KEY`, which is not in there. The server shows the last four characters of a key and nothing more. No log has it, also not with
`RUST_LOG=trace`: only whoever asks for the lines of that one library by name, `anthropic=trace`, gets all that a provider says, and a provider may repeat the key
([`RUST_LOG`](configuration.md#rust_log)).
It belongs to the address that it was entered for: with another one it has to be entered again, so that nobody can have it sent to themselves.

**After a backup is put back onto a server with another `ZETTEL_SECRET_KEY`**, or with none, the keys in it do not open. The connection says so on its page, and
_Check_ does nothing until the key is entered again. [`zettel verify`](backup.md#is-everything-whole) names each such connection. Nothing else is lost: the
workspaces keep their choice, and nobody is asked again.
