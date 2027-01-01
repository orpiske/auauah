# Auauah

One page for all the [Amaru Light](https://github.com/amaru-oss/amaru-light)
bots, on one machine or several. It shows what waits for you in any of them (questions,
approvals, blocked tickets, pull requests to review, agents to sign in, bots
that have not answered for 10 minutes) and how each bot is doing.

The page changes only what you ask for with a button: it starts, stops and
restarts bots, and on GitHub it adds a label to an issue, and approves and
merges pull requests. Any other click opens the bot, or the pull request, where
you act. The bots keep all their own state, and work the same when Auauah is not
running.

The top of the page is a row of cards with numbers. A click on one opens its
list below. The address keeps the open list, so you can bookmark it, and the
browser's tab shows how much waits for you.

## Run it

You need Rust, Node.js 22, and `amaru-bot` with `list --json`.

```sh
make install     # builds auauah into ~/.local/bin
auauah           # http://127.0.0.1:8700
```

Auauah runs on the machine itself, not in a container. It finds the bots
through `amaru-bot`, which also gives it each bot's token, so there is
nothing to set up.

## Start, stop and restart a bot

A stopped bot has a **Start** button in the list, on any machine. It does what
`amaru-bot run <bot>` does there: the bot keeps its port and its data, and gets
the image that `~/.config/amaru-bot/config` names. When a bot does not start, or
stops again within two minutes, its line says so.

Tick **Pull first** to download the newest image before the start. Without it,
only a missing image is downloaded. A pull that fails, such as of an image built
on that machine, leaves the bot stopped.

**Pull new** starts a bot that never ran on a machine: give it the image, and
the bot's name if it is not the one in the image's. The rest, such as the GitHub
token, comes from the `amaru-bot` config there. Auauah keeps the image in its
database, next to `auauah.yaml`, and uses it for the later starts from the page
instead of the one in the config. Without an `auauah.yaml`, which may be empty,
it forgets the image when it stops. `amaru-bot run` in a terminal does not know
it: set `<bot>.image` in the config for that. To change the image of a stopped
bot, use **Pull new** with its name. `amaru-bot forget <bot>` takes a bot out of
the list.

**Restart** and **Stop** are under the name of a bot that runs. They ask first, as
they interrupt its work. A restart uses the image that the bot runs, and
**Pull first** gets the newest version of it.

A click on a bot or its tickets opens its own page and signs you in there, when
the bot's version of Amaru Light takes the token from a link. Otherwise the page
asks for the token once: **Token** shows it. After **Pull new** it shows by itself
for an hour.

Whoever can open the page can read these tokens, and can run an image of their
choice on your machines, with your bot's GitHub token. Auauah cannot start the
bots listed in `auauah.yaml`.

## Bots on other machines

Name each machine in `auauah.yaml`:

```yaml
hosts:
  - name: macmini             # also a host of ~/.ssh/config
  - name: big
    ssh: me@192.168.1.30
```

Auauah then finds the bots there as it does on its own machine: it runs
`amaru-bot` over SSH for the list and the tokens, every 30 seconds. All the
rest it reads from the bots over the network, and so does your browser when you
click a link. Each machine needs three things:

1. Auauah's user can sign in with a key and no question. Try it on Auauah's
   machine, which also lets you accept the host's key:
   `ssh macmini amaru-bot list --json`. A key with a passphrase works only
   while an SSH agent that Auauah can reach holds it.
2. `amaru-bot` is in the usual `PATH`, or in `~/.local/bin`, `~/.cargo/bin`,
   `/opt/homebrew/bin` or `/usr/local/bin`. Otherwise set `amaru_bot` of the
   host to its path.
3. The bots accept connections from the network: set `bind = 0.0.0.0` in
   `~/.config/amaru-bot/config` there, then run `amaru-bot restart <bot>` for
   each one.

To start bots on a Linux machine with rootless Podman, run
`loginctl enable-linger` there once. Without it, Linux may stop them when
Auauah's SSH session ends. What the config gets with a command, such as
`gh_token_command`, must work there without a question too.

The links go to the address that SSH connects to. Set `address` when your
browser needs another one. In the lists a bot of another machine has the
machine's name too, such as `camel@macmini`. Take the bots that `amaru-bot`
finds there out of `bots`, or they show twice. When no bot runs on Auauah's own
machine, set `amaru_bot: ""`.

## Your GitHub

The page also shows the reviews asked of you, mentions and replies, your open
pull requests and your other unread notifications. It leaves out the reviews
that one of your bots has a ticket for. It reads GitHub once a minute and
changes nothing there.

It uses the account that `gh` is signed in with on Auauah's machine, and shows
its name: it must be you, not a bot. If it is a bot's, set `github.token` in
`auauah.yaml`. GitHub gives notifications only to a classic token with the
`notifications` or `repo` scope.

**Your move** has the pull requests that wait for you, with what is left to do:
your own with a conflict, a failing check, a review that asks for changes, an
unanswered review comment, or an approval that lets you merge it; and those of
others that ask for your review, or that got a push after you asked for changes.
The list has a part for each: ready to merge, yours to fix, reviews.
Comments made before the last push count as answered. Auauah looks every 5
minutes.

**Going stale** has the pull requests with no activity for 14 days
(`github.stale_days`): your own, those in your repositories, and those of the
`projects` in `auauah.yaml`, each of which can set its own `stale_days`. The
updates of Dependabot and Renovate are one line for each repository. Auauah
looks once an hour.

Both lists are in the tab **Pull requests**.

## Safe to merge

**Safe to merge** in the tab **Pull requests** lists what needs no closer look.
Untick what you want to look at yourself, and one click approves and merges the
others as you. The account of [Your GitHub](#your-github) needs write access to
the repository. Two kinds are safe:

- **Small updates by Dependabot**: minor and patch versions. An update of a 0.x
  version, such as 0.12 to 0.13, may break things and is left out, and so are
  preview versions. A group is as safe as its worst update.
- **Small documentation changes** by you or someone on your list `safe.people`:
  at most 10 lines added and removed (`safe.doc_lines`), in Markdown, AsciiDoc
  or reStructuredText. Texts that guide an agent, such as `AGENTS.md` and files
  in `prompts/`, are not documentation.

At least one check must have run, and none may have failed or still run. There
may be no conflict and no unanswered review. The end of the list says what was
left out, and why.

Auauah looks in your own repositories, the `projects` of `auauah.yaml` and all
the repositories of `safe.owners`, every 15 minutes or when you click **Look
again**.

It merges one at a time and reads each again right before: GitHub merges only the
commit that was checked. A documentation change with a new commit is skipped.
Merging one update often puts another in conflict: Auauah then waits up to 3
hours for Dependabot to rebase it and for its checks, and merges it if it still has
the same updates. Dependabot stops rebasing after 30 days, so for an older one
Auauah asks it with the comment `@dependabot rebase`.

You can leave the page while it merges, but a restart of Auauah ends it: what
was not merged is in the list again. The database keeps what each click merged.

## Suggestions for open issues

Auauah looks at the open issues of your projects and suggests what to do with
each: give it to a bot, ask a bot for an analysis, ask the reporter, or leave it
to a person. It adds a label on GitHub only when you click its button.

List your `projects` in `auauah.yaml`, with the labels they use, and the
`model` that judges: [auauah.example.yaml](auauah.example.yaml) shows both.
Restart Auauah after a change.

Rules come first. They set aside an issue that has an assignee, a bot's ticket,
an open pull request that closes it, a label a bot acts on, sub-issues, or an
open issue it depends on. The model judges the others from their text and
comments: it does not see the code, and has no access to GitHub. The issues'
text goes to the endpoint you set, so use another Auauah, with its own
settings, for projects that need another one.

### On the page

The card **Work to hand out** opens the list. The buttons at its top limit it to
a project or to one suggestion. The green button adds
the label it names to the issue, which gives it to your bot. The account of
[Your GitHub](#your-github) needs write access to the repository, and the label
must exist there.

**Not now** hides an issue until it changes. **Wrong** moves it to the suggestion
you choose, and Auauah keeps both. What you handled stays in its place as one
line, with **Undo**, until you close the list. Escape closes it.

Auauah reads the issues when it starts and then every hour (`triage_minutes`),
or when you click **Look again**. The model gets only new and changed issues,
and at most 200 a day (`model.daily_limit`). After a change of the prompt or
the model, the list offers to judge the old ones again. The suggestions and your
answers are in a database next to the settings file, such as `auauah.db`.

### As a report

`auauah triage` prints a report in Markdown. It judges every time and does not
use the database.

```sh
auauah triage > report.md                         # the projects of auauah.yaml
auauah triage amaru-oss/amaru-light --limit 10    # one project, ten issues
auauah triage amaru-oss/amaru-light --issue 42    # one issue
```

`--limit` is the number of issues of each project that go to the model, 40
unless you say otherwise.

### Your own prompt

Run `auauah prompt > triage.md`, edit the file and set `prompt: triage.md`.

## Your numbers

The tab **Your numbers** tells how much got finished in a week
and how much of your attention it took. The first number is the touches per merged pull
request: your reviews, comments, merges and answers to bots, divided by the
pull requests merged. Next to it are how long others and the bots waited for you, how many
pull requests needed a second round or a later fix, and what the bots cost.

Agents often work under your account. Auauah leaves out of your touches every
review and comment with a note that an AI wrote it, and counts the reviews
apart. One without such a note counts as yours. A batch of **Safe to merge** is
one touch, however many it merges.

Auauah counts your own pull requests anywhere, those that you reviewed or
commented on, and what you merged in the `projects` of `auauah.yaml`. It
reads at most 1,000 pull requests an hour, the newest first, so the first read
of thousands takes some hours. After that Auauah looks once an hour and reads
only what changed. The bots need a version of Amaru Light with `/api/insights`.

GitHub takes 5,000 requests an hour from your account, and everything that signs
in as you shares them: Auauah, `gh` and the bots that use your token. When they
are used up, Auauah says when it goes on, and asks nothing until then. An app
gives it a limit of its own.

### Read with a GitHub App

Auauah can read with a [GitHub App](https://github.com/settings/apps/new) and
keep your token for what only you can do. The app gets at least 5,000 requests
an hour of its own, and never writes.

1. Make the app. Turn its webhook off, and give it **read-only** access to these
   repository permissions: Checks, Commit statuses, Contents, Issues and Pull
   requests.
2. Generate a private key and save it next to `auauah.yaml`, readable only by
   you (`chmod 600`).
3. Install the app on your account, and on the organizations whose repositories
   you work in.
4. Name it in `auauah.yaml`:

   ```yaml
   github:
     app:
       client_id: Iv23...
       key: auauah.pem
   ```

The app reads issues, pull requests, their reviews, comments, checks and
history. Your token does the rest: labels and everything else that changes
GitHub, your notifications, and the searches, which ask for what is yours and
have a separate limit. It also reads what the app may not see, such as a private
repository without the app.

The page prints as a report, and **Download as Markdown** gives the same as a
file. So does the command, for last week unless you say otherwise:

```sh
auauah report > week.md
auauah report --week 2026-W52
auauah report --month 2026-12
auauah report --from 2026-12-01 --to 2026-12-15
```

Weeks go from Monday to Sunday in the time zone of Auauah's machine. Set
`working_hours` to also see the waits without nights and weekends.

## Settings

All optional, in `auauah.yaml` in the current folder or in
`~/.config/auauah/`: see [auauah.example.yaml](auauah.example.yaml). List
there the bots that `amaru-bot` did not start.

Auauah has no login. It listens on this machine only unless you change
`listen`; open it to a network only when you trust everyone on it.

### Open it from another computer

On the bots' machine, set `listen: 0.0.0.0:8700` in `auauah.yaml`. The links
to the bots then use the address you opened the page with. The bots must accept
connections from the network too: set `bind = 0.0.0.0` in
`~/.config/amaru-bot/config`, then run `amaru-bot restart <bot>` for each one.

## Development

`make check` and `make web-check` run what CI runs. For the page with live
reload, start `auauah`, then `npm run dev` in `web/`.

- `src/amaru_bot.rs` runs `amaru-bot`, here or over SSH; `src/client.rs` reads one bot's API.
- `src/fleet.rs` keeps the last answer of every bot in memory; `src/fleet/actions.rs`
  starts and stops one, and `src/fleet/open.rs` makes the links to its page.
- `src/github.rs` reads your GitHub.
- `src/pulls.rs` finds the pull requests that wait for you and the stale ones;
  `src/pulls/facts.rs` decides what is left to do.
- `src/safe/` decides what is safe to merge, and merges it.
- `src/metrics/` counts your numbers and writes the report about them.
- `src/triage/` makes the suggestions for open issues; `prompts/triage.md` is
  the built-in prompt.
- `src/attention.rs` decides what waits for you.
- `web/` is the page. Its tokens and basic components are copied from
  Amaru Light's `web/`.

## License

[Apache License 2.0](LICENSE)
