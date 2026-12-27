# Guide

- [The warning when you first open it](#the-warning-when-you-first-open-it)
- [Your first audit](#your-first-audit)
- [Reading the report](#reading-the-report)
- [Giving it more to check](#giving-it-more-to-check)
- [Your brand](#your-brand)
- [Before and after](#before-and-after)
- [Checks of your own](#checks-of-your-own)
- [With an AI agent](#with-an-ai-agent)
- [When something goes wrong](#when-something-goes-wrong)
- [What it can't see](#what-it-cant-see)
- [Removing it](#removing-it)

## The warning when you first open it

Windows and macOS warn about programs that aren't signed with a paid certificate. The warning
means they don't know the program. It doesn't mean they found something wrong.

**Check the file first, if you like.** Every download is built by GitHub from the public code,
and GitHub keeps proof of that. With [GitHub's command line tool](https://cli.github.com), run
this on the file you downloaded:

```
gh attestation verify everythingwp-windows.zip --repo jeushdev/everythingwp
```

**Windows.** Unpack the zip file: right-click it and choose *Extract All*. Double-click
`everythingwp.exe`. When Windows says it protected your PC, choose *More info*, then *Run
anyway*. If Smart App Control is on, there's no such button. Build the program with Rust
instead, as the readme shows.

**Mac.** Double-click the download to unpack it, then open the program once. macOS refuses it.
Open *System Settings*, *Privacy & Security*, scroll down to the message about everythingwp and
choose *Open Anyway*.

**Linux.** Unpack it with `tar xf everythingwp-linux.tar.gz`. There's no warning.

### Using it from any folder

The commands below assume your terminal can find the program. On Windows, put `everythingwp.exe`
in a folder of its own, search the Start menu for *Edit environment variables for your
account*, and add that folder to *Path*. On a Mac or Linux, run
`sudo mv everythingwp /usr/local/bin/`. Then open a new terminal window.

## Your first audit

Open the program, or type `everythingwp`. It asks for:

1. The website address.
2. Other pages to test. For a shop, add `/cart/`. A fast home page can hide a slow cart.
3. What else you can open: nothing, the WordPress dashboard, a WordPress login, or SSH.
4. The client's name for the report.

Then it runs and opens the report. It changes nothing on the site.

The same audit in one line:

```
everythingwp audit example.com /cart/ --client "Riverside Bakery"
```

Every audit gets its own folder inside `everythingwp-audits` in your home folder:

| File | What it's for |
| --- | --- |
| `report.html` | The client's report |
| `report-technical.html` | The same, with limits, sources and file lists |
| `summary.md` | A short version to paste into an AI chat |
| `audit.json` | Every fact and result, used for comparing audits |

To make a PDF, open the report and print it to PDF from the browser.

## Reading the report

**The first page** names the most likely cause and up to five fixes, with the first one to do
on top. Each says how sure we are:

- **Likely cause**: a measurement and the way the site is set up both point to it.
- **Possible cause**: there's one sign of it, but no second one.
- **Not clear yet**: the evidence disagrees or is missing. The report says how to find out.
- **Worth fixing**, **Security** and **Upkeep**: real problems that don't explain the speed.

**How speed is measured.** Each page is opened at least three times normally and three times in
a way that skips most caches. The report shows the middle time and the range. The good limits
are Google's: 0.8 seconds before anything can appear, and 0.6 seconds for the server's own
answer. A page that starts in time but needs more than 1.8 seconds to arrive completely is
reported too, which is our own limit.

A page can arrive fast and still stay blank, because browsers wait for some scripts and styles
before they show anything. Those that take over a second are timed twice more. If nothing can
appear within 1.8 seconds, which is Google's limit, the report names the file. That includes a
style that another style loads, and files at the start of the page's body.

Some themes and page builders hide the page until a script shows it, for example to fade it in.
This program doesn't run the page, so it can't see that, and such a page can stay blank while the
report finds nothing wrong. Open the site on a phone, or add Google's test, which uses a browser.

When the visits that skip the cache fail, the headline says so, because the page could still be
slow for logged-in people. The time depends on where you test from, so the report says where
that was. Use `--from "Manila, home connection"` to word it yourself.

**Limits marked "our own"** are our judgement, not a published standard. Examples are 300 KB for
one image and 512 MB of memory for a shop.

## Giving it more to check

The address alone answers about a third of the 25 checks. Each kind of access adds more.

### The WordPress dashboard

This adds the most and doesn't need hosting access. You save two pages from *Tools, Site
Health*. Run `everythingwp explain site-health` for the steps, then:

```
everythingwp audit example.com --status "Site Health.html" --info info.txt
```

Delete the two files afterwards. The saved page holds temporary security codes.

### A WordPress login

This saves you from copying pages, but WordPress shows less this way.

```
everythingwp login example.com
```

It opens WordPress's own page for making an application password, uses the password once, and
deletes it from the site. Then it prints the audit command to run next. The site must use HTTPS.

### The hosting server

This is for people who already use SSH or a terminal in their hosting panel. It adds the
server's load and memory, free disk space, repeated PHP errors and old data in the database.

```
everythingwp audit example.com --ssh myclient
```

`myclient` is whatever you type after `ssh`. Without SSH, you can run the script yourself:
`everythingwp explain server` shows how. The script only reads. To see it first, run
`everythingwp server-script`.

### A free Google key

Google's test adds a score, the full weight of the page, and what real visitors get.

```
everythingwp explain google-key
everythingwp key set
```

Later audits use the key by themselves. Add `--no-google` to leave it out, or `--desktop` to
test as a computer instead of a phone. Google receives the address of each page you audit.

Add `--design` for an extra section about four things Google's test can measure: text that's hard
to read, buttons too small to tap, whether the page is set up for phones, and content that jumps
while loading. It measures. It doesn't judge taste, and it never changes the likely cause.

## Your brand

```
everythingwp brand --name "Your Studio" --contact "you@example.com" --color "#1a6b54" --logo logo.png
```

New reports use it. To redo an old one, run `everythingwp report` with that audit's folder. Run
`everythingwp brand` alone to see what's set.

## Before and after

Run an audit, fix something, and run it again from the same place. Then:

```
everythingwp compare example.com
```

It compares the two latest audits of that site and writes a page that shows what got better,
what got worse, and what only looks different because times vary. To choose the audits, give
their two folders. `everythingwp audits` lists them all.

## Checks of your own

Write them in a text file. Each names one fact, a limit, and the words for your report:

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

`everythingwp explain custom-checks` lists every fact. There's a longer
[example file](../examples/custom-checks.toml). A check file can't run code, and its results
never change the likely cause.

## With an AI agent

`everythingwp skill --claude` teaches Claude Code how to use the program. `everythingwp skill
--to FOLDER` does the same for another agent's skills folder. The agent runs the audit, reads
the result and explains it. It's told to ask before it changes anything, and never to ask for
your password.

Scripts can use `--json --no-questions`, which prints one JSON object and never waits for an
answer. `everythingwp explain exit-codes` lists the exit codes.

## When something goes wrong

**"The site turned the test away."** A firewall such as Cloudflare or Wordfence blocked the
visits. That says nothing about the site's speed. Ask whoever runs the firewall to let you
through, or try another connection. Some hosts send a bot check that looks like a normal page.
The program recognises the common ones and doesn't audit them as if they were the site.

**"Clear the files your CDN has stored."** The site already tells browsers to keep its files for
long enough, but the CDN in front of it still sends copies from before that setting. Clear the
CDN's cache once. Changing the site's settings again won't help.

**"The site's speed changed too much between visits."** Run it again at a quiet time and at a
busy time.

**The result differs from another tool.** Other tools test from their own servers, often on
another continent and with a slow phone. Compare audits made from the same place.

**A site on your own computer or network** is refused at first, so that a website can't trick
the program into opening your router. Add `--allow-private` to test it.

**WordPress doesn't offer application passwords.** The site isn't on HTTPS, or a security plugin
switched them off. Use the dashboard way.

## What it can't see

- Whether an image is larger than its place on the screen, videos, embeds, and files
  that scripts or styles load, such as fonts. Google's test shows these.
- What a computer downloads. Images are chosen as a phone would choose them (412 pixels wide,
  2.625x screen), from the sizes and formats the site offers. Images that load late, or whose
  size depends on the page's styles, are estimates. The report never calls those large.
- Speed for visitors somewhere else in the world.
- Why a plugin is slow inside. It can say that building the page is slow and list the usual
  reasons, but not which plugin.
- Hacked files. This isn't a security scanner.

## Removing it

Delete the program. If you saved a key or password, run `everythingwp key forget` and
`everythingwp login example.com --forget` first. Your audits are in `everythingwp-audits` in your
home folder, and your brand is in the `everythingwp` settings folder that `everythingwp brand`
shows.
