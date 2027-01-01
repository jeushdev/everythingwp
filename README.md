# everythingwp

**Finds out why a WordPress site is slow, and writes a report you can hand to a client.**

Give it a website address. It measures the site, names the most likely cause, says how sure it
is, and lists what to fix first. There's no plugin to install, and it doesn't change the site's
content or settings.

![The first page of a sample report](docs/sample-report.png)

This [sample report](docs/sample-report.html) comes from a practice site with faults planted in
it. Download it and open it in a browser.

**On this page:** [Why use it](#why-use-it) ·
[Install](#install) ·
[Your first audit](#your-first-audit) ·
[What you get](#what-you-get) ·
[What it checks](#what-it-checks) ·
[Check more](#check-more) ·
[How it decides](#how-it-decides) ·
[Before and after](#before-and-after) ·
[Your brand](#your-brand) ·
[Your own checks](#your-own-checks) ·
[AI agents](#with-an-ai-agent) ·
[Commands](#commands) ·
[Privacy and safety](#privacy-and-safety) ·
[Questions](#questions) ·
[Help and contributing](#help-and-contributing)

## Why use it

Most speed tools give you a score and a long list of warnings. You still have to work out which
one matters, then explain it to a client. everythingwp does that part.

- **One cause, not forty warnings.** It says what most likely makes the site slow and gives you
  up to five fixes in order. When the evidence isn't clear, it says so.
- **Works with the access you have.** The address alone is enough to start. Hosting access is
  never required.
- **A report for clients.** It's in plain language with your name, logo and colour, in one file
  that opens anywhere. You also get a technical version for yourself.
- **Proof that a fix worked.** Audit again afterwards and compare the two.
- **By hand or with an AI agent.** It asks questions if you like, or runs from one line. It
  doesn't need an AI account.

It's made for freelancers, agencies and site owners who look after WordPress sites.

## Install

Download the file for your computer from the
[releases page](https://github.com/jeushdev/everythingwp/releases) and unpack it.

| Computer | File |
| --- | --- |
| Windows | `everythingwp-windows.zip` |
| Mac with an Apple chip | `everythingwp-mac-apple.tar.gz` |
| Mac with an Intel chip | `everythingwp-mac-intel.tar.gz` |
| Linux | `everythingwp-linux.tar.gz` or `everythingwp-linux-arm.tar.gz` |

Windows and macOS warn about the download, because it isn't signed with a paid certificate. The
[guide](docs/guide.md#the-warning-when-you-first-open-it) shows how to check where the file came
from and how to open it. It also shows how to
[use the program from any folder](docs/guide.md#using-it-from-any-folder).

If you have [Rust](https://rustup.rs) 1.89 or newer, you can run this instead:

```
cargo install --locked --git https://github.com/jeushdev/everythingwp --tag v0.1.0
```

### Build it from the source

You need [Rust](https://rustup.rs) 1.89 or newer. In the folder that holds this readme, run:

```
cargo build --release
```

The program is then in `target/release`. To use it from any folder, run
`cargo install --path .` instead.

## Your first audit

**With questions.** Open the program. On Windows, double-click `everythingwp.exe`. It asks for
the website address and what else you can open, runs the audit, and shows the report in your
browser.

**With one line.** Type this in a terminal:

```
everythingwp audit example.com
```

This is what it prints for a slow site. The numbers come from our practice site, with the
address and folder changed:

```
Your website rebuilds its home page for every visitor

This is the most likely reason it feels slow. Visitors wait 1.3 seconds before anything
can appear, and 0.8 seconds or less is good. Turning on page caching should help most
visitors. Building the page is also slow in itself, so that cause still needs to be found.
How sure we are: likely

Fix these first
  1. Turn on page caching (likely cause, about an hour)
  2. Find out why building a page is slow (not clear yet, two to three hours)

9 of 25 checks ran. 2 need attention, 6 are fine and 1 is for information.

Report:    everythingwp-audits/example.com/2026-12-26-010425/report.html
```

One page usually takes under a minute. You can test up to five pages of a site at once. For a
shop, add the cart, because a fast home page can hide a slow cart:

```
everythingwp audit example.com /shop/ /cart/ --client "Riverside Bakery"
```

## What you get

Every audit gets its own folder inside `everythingwp-audits` in your home folder:

| File | What it's for |
| --- | --- |
| `report.html` | The client's report |
| `report-technical.html` | The same, with limits, sources and file lists |
| `summary.md` | A short version to paste into an AI chat |
| `audit.json` | Every fact and result, used for comparing audits |

The reports load nothing from the internet, so you can email them or open them offline. To make
a PDF, print the report from your browser.

## What it checks

There are 25 checks. The last column shows what you need for each one. Any one of the things
listed is enough.

**The page**

| Check | What counts as good | What you need |
| --- | --- | --- |
| Server response | 0.8 s for the whole wait, 0.6 s for the server's own answer, and 1.8 s\* until the whole page has arrived | Address |
| Page cache | Visitors get a stored copy | Address |
| Compression | Text files are sent compressed | Address |
| Browser caching | A year or longer for files that never change | Address |
| Size of files named in the page | On a phone, flagged above 5,000 KiB. Names videos that start by themselves. Never called fine, because styles and scripts load more | Address |
| Images | No image over 300 KB\* on a phone, and a hint if the first big one is set to load late | Address |
| Scripts and styles | No scripts that hold up the start of the page, at most 5 style files\*, and none so slow that nothing shows within 1.8 s | Address |
| Missing files | The page names no files that are gone\* | Address |
| Redirects | Fewer than two, and none that makes the wait too long\* | Address |
| Google speed score | 90 or more | Google key |

**WordPress**

| Check | What counts as good | What you need |
| --- | --- | --- |
| WordPress version | The latest | Dashboard, login or server |
| Plugins | No updates waiting and none unused | Dashboard, login or server |
| Theme | No updates waiting and at most one spare | Dashboard or login |
| Memory limit | 256 MB, or 512 MB for shops and page builders\* | Dashboard |
| Debug mode | Off | Dashboard |
| Scheduled tasks | Running on time | Dashboard |

**The database**

| Check | What counts as good | What you need |
| --- | --- | --- |
| Database size | For information | Dashboard, login or server |
| Settings loaded on every page | Under 800 KB | Dashboard or server |
| Object cache | WordPress doesn't suggest one | Dashboard |
| Old revisions and expired data | For information | Server |

**The hosting**

| Check | What counts as good | What you need |
| --- | --- | --- |
| PHP version | Still supported, and ideally 8.4 or newer | Dashboard or login. Some sites also show it to every visitor |
| PHP code cache | On | Dashboard |
| Server load and free memory | Load below 1 per core, 10% memory free\* | Server |
| Disk space | 100 MB or more free | Dashboard or server |
| Repeated errors in the PHP log | None | Server |

\* Our own limit, not a published standard. The technical report names the source of every limit.

With the dashboard, you also see WordPress's own security results. They have their own place in
the report and never count as a reason the site is slow. everythingwp isn't a security scanner.

## Check more

Start with the address. Add whatever else you already have, and combine them if you like.

| You have | Checks it can run | How to add it |
| --- | --- | --- |
| Only the address | 9, or 10 when the site shows its PHP version | Nothing to add |
| The WordPress dashboard | 12 more | `--status` and `--info` |
| A WordPress login | 5 more | `everythingwp login` |
| SSH or a hosting terminal | 8 more | `--ssh` or `--server` |
| A free Google key | 1 more, plus what real visitors experience | `everythingwp key set` |

Some checks can be done in more than one way, so the numbers overlap.

### The WordPress dashboard

This adds the most. You save two pages from *Tools, Site Health*, then run:

```
everythingwp audit example.com --status "Site Health.html" --info info.txt
```

`everythingwp explain site-health` shows every step. Delete the two files afterwards, because
the saved page holds temporary security codes.

### A WordPress login

```
everythingwp login example.com
```

It opens WordPress's own page for making an application password, which is separate from your
real one. It uses that password once and deletes it from the site. Then it prints the audit
command to run next. The site must use HTTPS.

### The hosting server

```
everythingwp audit example.com --ssh myclient
```

Use the name you normally type after `ssh`. It runs one
[script that only reads](server/everythingwp-server.sh). Without SSH, you can run the same
script in your hosting panel's terminal: `everythingwp explain server` shows how.

### A free Google key

```
everythingwp explain google-key
everythingwp key set
```

This adds Google's speed test and, for sites with enough visitors, how fast the site was for
real people. Add `--design` for an extra section on text that's hard to read, small buttons,
phone setup and content that jumps while loading.

## How it decides

1. **It measures each page several ways.** It opens the page at least three times normally, and
   three times in a way that skips most caches. The difference shows whether the site is slow at
   building pages, missing a cache, or both.
2. **It looks for a setting that explains the measurement.** For example, a slow page and no
   sign of a page cache point to the same cause.
3. **It says how sure it is.**

| Words in the report | What they mean |
| --- | --- |
| Likely cause | A measurement and the way the site is set up both point to it |
| Possible cause | There's one sign of it, but no second one |
| Not clear yet | The evidence disagrees or is missing. The report says how to find out |
| Worth fixing, Security, Upkeep | Real problems that don't explain the speed |

If a firewall blocks the test, or the site's speed changes too much between visits, it tells you
that and doesn't guess. An AI never decides the result.

### What it can't see

- Which plugin makes a page slow to build. It can say that building is slow and list the usual
  reasons.
- The site's speed for visitors in another part of the world. It measures from your computer.
- Videos, embeds, fonts and other files that styles or scripts load, or images larger than their
  place on the screen. Google's test covers these.
- A page that stays hidden until a script shows it, which some themes and page builders do. Only a
  browser can tell when it appears.
- Hacked files.

### How the answers are checked

Our own tests can't show that an answer is right, only that it hasn't changed. So every change to
the code is also compared with something outside it, and a difference fails the tests:

| Part of the audit | Compared with |
| --- | --- |
| Files, images, sizes, compression, browser caching, missing files, redirects and waiting times | Real Chrome as a phone, on 61 awkward pages and a WordPress site |
| A file that keeps the page blank | When real Chrome first shows something |
| Facts from Site Health, a login and the server script | What a practice WordPress says it really runs with |
| The cause and the list of problems | Faults planted in that WordPress one at a time. Each has to be found, and nothing else |

These parts have only our own tests, so check them more carefully:

- Google's results. They are read from saved examples, not from live tests.
- Server load, free memory and repeated errors in the PHP log.
- Updates that are waiting. Only made-up ones have been planted.
- Old copies in a CDN, bot checks other than the few we rebuilt, and visitors who are far away.
- The wording of causes and fixes, which is our judgement.

What only a browser can know, such as whether a late image is ever shown, is marked as an estimate
and never becomes something to fix.

## Before and after

Audit the site, fix something, and audit it again from the same place. Then run:

```
everythingwp compare example.com
```

It writes a page that shows what got better, what got worse, and what only looks different
because times vary.

![A comparison of two audits](docs/sample-comparison.png)

## Your brand

```
everythingwp brand --name "Your Studio" --contact "you@example.com" --color "#1a6b54" --logo logo.png
```

New reports use it. To redo an old one, run `everythingwp report` with that audit's folder.

## Your own checks

Add rules of your own in a text file. You don't need to write code:

```toml
[[check]]
id = "plugin-count"
name = "Number of plugins"
fact = "wordpress.plugins_active"
problem_when = "over"
limit = 30
title = "Review the plugin list"
why = "The site runs {value} plugins, and our rule is 30."
how = "Go through the list with the client and remove what nobody uses."
```

```
everythingwp audit example.com --info info.txt --checks my-checks.toml
```

`everythingwp explain custom-checks` lists every fact you can use, and there's a longer
[example file](examples/custom-checks.toml).

## With an AI agent

Agents that can run commands on your computer, such as Claude Code, can do the audit for you.
Run this once:

```
everythingwp skill --claude
```

Then ask: *"Audit example.com with everythingwp."* For another agent, use
`everythingwp skill --to FOLDER` with its skills folder. The agent is told to ask before it
changes anything, and never to ask for your password.

In a plain chat window, paste the `summary.md` file that every audit makes.

**For scripts,** `--json --no-questions` prints one JSON object and never waits for an answer:

```
everythingwp audit example.com --json --no-questions
```

| Exit code | Meaning |
| --- | --- |
| 0 | The audit worked. The site can still have problems |
| 1 | Something went wrong on this computer |
| 2 | The command was typed wrongly |
| 3 | Something is missing that a person has to give |
| 4 | The website or its firewall turned the test away |
| 5 | The page didn't load |

## Commands

| Command | What it does |
| --- | --- |
| `everythingwp` | Asks a few questions, then runs an audit |
| `everythingwp audit ADDRESS` | Audits a site, or up to five of its pages |
| `everythingwp compare ADDRESS` | Compares the site's last two audits |
| `everythingwp audits` | Lists saved audits |
| `everythingwp report FOLDER` | Makes a saved audit's reports again |
| `everythingwp brand` | Shows or sets your name, logo and colour |
| `everythingwp login ADDRESS` | Collects facts with a WordPress login |
| `everythingwp key set` | Saves a Google key. `key status` and `key forget` go with it |
| `everythingwp server-script` | Prints the script for the hosting server |
| `everythingwp skill` | Teaches an AI agent to use the program |
| `everythingwp explain TOPIC` | Shows the steps for each kind of access |

Useful additions to `audit`:

| Option | What it does |
| --- | --- |
| `--client "NAME"` | Puts the client's name in the report |
| `--from "Manila, home connection"` | Says where you tested from |
| `--open`, `--no-open` | Opens the report when it's done, or doesn't |
| `--out FOLDER` | Saves the audit somewhere else |
| `--desktop` | Asks Google to test as a computer instead of a phone |
| `--no-google` | Leaves out Google's test |
| `--allow-private` | Lets you test a site on your own computer or network |

Add `--help` to any command to see everything it accepts.

## Privacy and safety

- **It doesn't change the site's content or settings.** It opens pages the way a visitor does,
  and the server script only reads. The one thing it can add is the application password you
  approve for `login`, which it deletes after use unless you choose to save it.
- **Audits stay on your computer**, and on Mac and Linux only your own user can read them.
  There's no account and no tracking. With a Google key, Google receives the address of each
  page you audit. If you use an AI agent or paste the summary into a chat, that service sees
  what you give it.
- **Passwords and keys** never go in reports, saved audits or logs. The ones you choose to save
  go in your computer's own password store.
- **Websites are treated as untrusted.** Reports can't run code, and a site can't send the
  program to a private address on your network.

Reports describe a site in detail, so share them only with people who should see that. Audit
only sites you own or have permission to test. [SECURITY.md](SECURITY.md) has more, and shows
how to report a problem privately.

## Questions

**Will it slow down the site?** An audit opens each page up to 19 times, one at a time with short
pauses, and downloads the files it names, up to 200 of them. It asks for a few of those again when
they were slow or came from an old copy.

**It says the site turned the test away.** A firewall such as Cloudflare or Wordfence blocked
it. That says nothing about the site's speed. Ask whoever runs the firewall to let you through,
or try another connection.

**Why does another tool show a different number?** Other tools test from their own servers,
often far away and with a slow phone. Compare audits made from the same place.

**Does it work on sites that aren't WordPress?** The page checks do. The rest needs WordPress.

**Does it work with a dashboard in another language?** That hasn't been tested yet. If something
is read wrongly, please [tell us](CONTRIBUTING.md).

**What has it been tested on?** Practice sites running WordPress 6.8 and 7.2, with faults
switched on one at a time to see whether it finds each one. It has also audited a few real
WordPress sites, from their address alone. Signing in to a real site, and its hosting server,
haven't been tried yet, so reports of wrong results help a lot.

**How do I remove it?** Delete the program. The [guide](docs/guide.md#removing-it) shows how to
clear saved keys, audits and settings too.

## Help and contributing

- The [guide](docs/guide.md) covers everything here in more depth.
- Found a wrong cause? That's the most useful thing you can report. Use the "Wrong result" form
  under [issues](https://github.com/jeushdev/everythingwp/issues).
- [Contributing](CONTRIBUTING.md) explains how to help. Your own checks, translations and better
  wording need little or no Rust. It also describes how the code is arranged.
- [Release notes](CHANGELOG.md) list what changed.

## Licence

Free under the [MIT licence](LICENSE). everythingwp isn't affiliated with or endorsed by
WordPress, the WordPress Foundation or Google.
