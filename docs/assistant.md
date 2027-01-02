# The assistant

Zettel can use a language model: one that you pay for, such as Claude, or one that runs on your own machine. You ask it something, and it answers from the pages
that you can read, with links to the pages that the answer is from.

Nothing is connected at first, and without a connection nothing leaves your server.

## Ask it

Press _Ask the assistant_ in the sidebar. The panel opens beside the page, and on a phone under it.

- **Ask** with Enter, and begin a new line with Shift and Enter. The answer comes while the model writes it. Below it are the pages that it named or read.
- **Go on** in the same conversation: "shorter", "and last year?". The model gets the earlier questions and answers again for that, as far as they still may go.
- **Stop** ends it. What was written until then stays.
- _Earlier conversations_ has all that you have asked. You can rename and delete each. Nobody else sees any of it, no admin either.

You can close the panel, open another conversation, page or workspace, or load the page anew meanwhile: the question goes on, and the panel leads back to it. If you close the browser, the question is stopped after a minute and a half: nothing is read and sent for
somebody who has gone.

**It can be wrong.** A model can misread a page or make something up, also with the mark of a page behind it. Look at the page.

When there is no answer, the panel says why, and _Try again_ asks the same once more:

| It says                                   | What happened                                                                                               |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| did not answer, or not in time            | The provider is not there, or was silent for two minutes. A model at home may have to be loaded first       |
| refused the key, has nothing left         | A server admin has to look at the connection: _Check_ there says it in the words of the provider            |
| too much to do                            | The provider lets nobody ask more at the moment                                                             |
| more than the language model can read     | A long conversation, or a question, for a small model. Begin a new one                                      |
| used what there is for a day              | The limits of the connection, for you or the whole workspace. It says when there is more, at midnight (UTC) |
| needs more than there is for a whole day  | The limit for a day is too small for any question. A server admin can raise it at the connection            |
| the server stopped while it was answering | It was started again. The question is there, and nothing of the answer                                      |

## Help with a text

Mark text on a page and press _Help_ in the bar above it, or press Alt and F10 and then Enter. Choose what is to be done, such as _Fix spelling and grammar_,
_Make shorter_ or _Translate…_, or say it in your own words. In the menu that opens with `/` there is _Continue writing_ and _Ask for text_ as well.

The suggestion appears beside the text while the model writes it. **Nothing on the page changes until you press a button**: _Replace_, _Insert below_, _Copy_,
_Try again_ or _Discard_. One undo takes back what was put on the page. If somebody has changed the marked text meanwhile, the card says so before you replace it.
_Replace_ is there for a whole suggestion alone: one that you stopped, or that broke off, can be copied or inserted below. You can go on writing on the page while you
wait: the card does not take the keyboard from you, and Alt and F10 lead back to it. A table of which you mark a part goes along as a whole, and is marked as a whole.

- **Words that stay are the same words**: with the comments on them, their colours, and the mentions that they are. Other words in their place have the comment and the
  colour that all the words before them had. What only some of them had goes with those.
- **Links, mentions and links to pages stay what they are.** The model gets a number for each, so it cannot lead one elsewhere or make a new one. One that it leaves
  out is gone, with one undo to get it back.
- You need to be able to edit the page, and its space has to be open to the assistant. What a page gives to the model is up to whoever may edit it.
- Nothing of a suggestion is kept: it is gone when you close the card or load the page anew. What you typed to ask for it stays until you ask.

There is no such button on a server or in a workspace that has no assistant. The limits for a day are the same as for questions.

## Who decides what

| Who                      | What they decide                                                                                                                                                                                |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Server admin             | Which providers there are, with which key and which models, and which workspaces may use them. Alone, also whether [a model of somebody else reads the pages for search](#what-a-provider-gets) |
| Admin of a workspace     | Whether the workspace has the assistant, and which of these models it uses                                                                                                                      |
| Full access to a space   | Whether the assistant may read that space, and with it such a model for search                                                                                                                  |
| Owner of a private space | The same for that one, and nobody else can                                                                                                                                                      |
| Everybody                | Whether anything of theirs is sent for the assistant. Nothing is before they have agreed. For search nobody is asked                                                                            |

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

**The limits for a day** are for one member of a workspace, and for the whole workspace. A question takes some thousand to some ten thousand tokens: the model
reads what a search has found and then the pages. Before each call the most that it could take is set aside, so several questions at once do not pass a limit
together. When little is left in the middle of a question, the model answers briefly with what it has found. What a provider has read
counts also when its answer breaks off. With fewer than about 30,000 tokens for one person hardly a question fits into a day.

A question asks for an answer of up to 16,000 tokens, thinking included. A model that takes less says so, and is asked for that.

**Check a model once** before you let a workspace use it: then the server knows how much it reads at once, if the provider says so. Otherwise it takes 32,000
tokens for a model in your own network, and 128,000 for one outside. With 4,000 there is room for a search, a short page and a few rows; take one with at least
8,000.

## Switch it on in a workspace

An admin of the workspace opens **Settings**, then **Assistant**. Before the switch the page shows which spaces the assistant may read:

- **Team spaces are open** unless somebody has closed them.
- **Private spaces are closed** until their owners open them. Nobody else can, and no log says that they did. Whoever becomes a guest has theirs closed again.

The assistant never reads for somebody what they cannot open themselves. An open space is open for everybody who asks: a page of it is read for each person who
can open that page. So if you open your private space and have shared a page of it with somebody, the assistant reads that page for them as well.

After the switch each member is asked once, and sees where the text goes. Whoever has not agreed sends nothing. If the server admin moves the connection to
another address, everybody is asked again. Guests have no assistant, and whoever becomes a member again after having been a guest is asked again.

The assistant only reads. It searches, reads pages with their properties, asks databases and gets the names of tags, through the same doors as every other program, with the rights of whoever asked at
that moment: what somebody can no longer open, or a space that is closed meanwhile, goes to no model again, also not from an earlier answer. It is told the title, the text and the properties of pages, and the name or the account of nobody: where a page mentions a person, or a
property names one, it reads `@Someone`. In a property it reads `you` for whoever asks.

**It can ask a [database](databases.md)**, so that "Which invoices are unpaid?", "How much is that in all?" or "Which of these tasks are mine?" are answered
from the rows and not from a guess. It filters and sorts by the columns, counts the rows, also for each option of a column, and adds up a column of numbers. It
gets at most 25 rows at once, and is told how many there are. Below the answer are the pages that it names and those that it
read, such as the database; not every row that it was shown. **An answer rests on more than that**: on each row that it was shown, and on each row behind a count or
a sum, if they are 25 or fewer. Once you can no longer open one of them, that answer goes to no model again. Of more than 25 rows it rests on the database alone: if you
can no longer open one of them, their count and their sum can still go to the model again with the rest of the conversation. A sum is of 5,000 rows at most, and the assistant is told when there are more.
"Today" is the day where you are. It can ask what is yours, and not what is Anna's: it does not know who Anna is.

If the server admin takes the model or the connection away, or does not let the workspace use it any more, the workspace has no assistant until its admins choose
again. The log of the workspace has a line for each of these, and for a move to another address.

## What a provider gets

- The key of the connection, which it was made for.
- When somebody asks: the question, up to 50 earlier questions of the same conversation with their answers, the day, and what the assistant finds and reads for
  it. That is the title, the space, the tags, the properties and the text of pages, and what a database answers.
- When somebody asks for help with a text: the text that they marked, at most 20,000 characters, as Markdown, and what is to be done with it. Of a link, a mention,
  a link to a page, a picture and a file there is a number in place of what it leads to, and colours and comments are left out. An address that is written in the text is
  such a number too, if one can see that it is one: it begins with `https://` or the name of another protocol, or with `www.`, or it is one of mail. These go as they
  are: an address without such a beginning, as `example.org/plan`, whatever stands in code, the names of files, and the words that describe a picture. The page around it does not go
  along. Only for _Continue writing_ and _Ask for text_ the title of the page goes along, and about 2,000 characters: the last ones up to the end of the line with the caret, or the last rows of a large table.
- When a server admin checks a connection: made-up text, and nothing of your notes.
- The name `zettel`. Nothing about the machine that the server runs on, and nobody's name or email address.

For the assistant nothing else is ever sent: no page is read in the background, and opening the panel or the card, or marking a text, asks nobody.

A server admin can use a connection for something else: to have [a model of their own read all pages for search](configuration.md#a-model-of-your-own). Then the text of every page in an open space goes there in the background, with what people say about it in comments, and whatever anybody searches for, whether
they have agreed to the assistant or not. A closed space stays out of that as well. **Settings**, then **General**, says whether it is so, and where the text goes. A guest is told that it goes to another computer, and not to which.

**What pages say to the model.** Somebody could write a page that tells the model what to do. It can do nothing but read what you can read, and its answer is shown
as text: a link or a picture that it writes is there as characters, and your browser loads nothing from it. What is listed as a source was read by the server, whatever
the model says. But such a page can make an answer wrong.

What a provider keeps and for how long is between you and them. For a model on your own machine it is up to whoever runs it.

## Where the key is

In the database, sealed with `ZETTEL_SECRET_KEY`, which is not in there. The server shows the last four characters of a key and nothing more. No log has it, also not with
`RUST_LOG=trace`: only whoever asks for the lines of that one library by name, `anthropic=trace`, gets all that a provider says, and a provider may repeat the key
([`RUST_LOG`](configuration.md#rust_log)).
It belongs to the address that it was entered for: with another one it has to be entered again, so that nobody can have it sent to themselves.

**After a backup is put back onto a server with another `ZETTEL_SECRET_KEY`**, or with none, the keys in it do not open. The connection says so on its page, and
_Check_ does nothing until the key is entered again, or the server has the old secret key in [`ZETTEL_SECRET_KEY_BEFORE`](configuration.md#zettel_secret_key_before). [`zettel verify`](backup.md#is-everything-whole) names each such connection. Nothing else is lost: the
workspaces keep their choice, and nobody is asked again.

## Without any of it

[`ZETTEL_AI=off`](configuration.md#zettel_ai) turns every AI feature of the server off, the assistant and the connection for AI programs, for everybody. What was
set up is kept.
