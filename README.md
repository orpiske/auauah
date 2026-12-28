# Auauah

One page for all the [Amaru Light](https://github.com/amaru-oss/amaru-light)
bots on a machine. It shows what waits for you in any of them (questions,
approvals, blocked tickets, pull requests to review, agents to sign in) and
how each bot is doing.

The page only shows things for now: a click opens the bot, or the pull
request, where you act. The bots keep all their own state, and work the same
when Auauah is not running.

The top of the page is a row of cards with numbers. A click on one opens its
list below.

## Run it

You need Rust, Node.js 22, and `amaru-bot` with `list --json`.

```sh
make install     # builds auauah into ~/.local/bin
auauah           # http://127.0.0.1:8700
```

Auauah runs on the machine itself, not in a container. It finds the bots
through `amaru-bot`, which also gives it each bot's token, so there is
nothing to set up.

## Your GitHub

The page also shows the reviews asked of you, mentions and replies, your open
pull requests and your other unread notifications. It leaves out the reviews
that one of your bots has a ticket for. It reads GitHub once a minute and
changes nothing there.

It uses the account that `gh` is signed in with on Auauah's machine, and shows
its name: it must be you, not a bot. If it is a bot's, set `github.token` in
`auauah.yaml`. GitHub gives notifications only to a classic token with the
`notifications` or `repo` scope.

## Settings

All optional, in `auauah.yaml` in the current folder or in
`~/.config/auauah/`: see [auauah.example.yaml](auauah.example.yaml). List
there the bots that `amaru-bot` did not start, such as one on another machine.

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

- `src/amaru_bot.rs` runs `amaru-bot`; `src/client.rs` reads one bot's API.
- `src/fleet.rs` keeps the last answer of every bot in memory.
- `src/github.rs` reads your GitHub.
- `src/attention.rs` decides what waits for you.
- `web/` is the page. Its tokens and basic components are copied from
  Amaru Light's `web/`.

## License

[Apache License 2.0](LICENSE)
