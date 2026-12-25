# everythingwp

Finds out why a WordPress site is slow, and writes a report you can hand to a client.

- **Nothing to install on the site.** Start with just its address. Add the WordPress dashboard,
  a login or a free Google key when you have them, and more gets checked.
- **It names a likely cause and what to fix first,** instead of a long list of warnings. When
  the evidence isn't clear, it says so.
- **It only reads.** It never changes anything on the site.
- **Your name, logo and colour** go on the report, which is one file that opens anywhere.
- **Works by hand or with an AI agent.** It doesn't need an AI account.

![The first page of a sample report](docs/sample-report.png)

This [sample report](docs/sample-report.html) comes from a practice site with faults planted
in it. Download it and open it in a browser.

## Install

Download the file for your computer from the [releases page](https://github.com/jeushdev/everythingwp/releases)
and unpack it.

| Computer | File |
| --- | --- |
| Windows | `everythingwp-windows.zip` |
| Mac with an Apple chip | `everythingwp-mac-apple.tar.gz` |
| Mac with an Intel chip | `everythingwp-mac-intel.tar.gz` |
| Linux | `everythingwp-linux.tar.gz` or `everythingwp-linux-arm.tar.gz` |

Windows and macOS warn about the download, because it isn't signed with a paid certificate.
The [guide](docs/guide.md#the-warning-when-you-first-open-it) shows how to check where the
file came from and how to open it.

If you have [Rust](https://rustup.rs), you can build it yourself instead:
`cargo install everythingwp`

## Your first audit

Open the program and answer its questions. On Windows, double-click `everythingwp.exe`. It
asks for the website address and what else you can open, runs the audit, and shows the report
in your browser.

Or type one line:

```
everythingwp audit example.com
```

A page with nothing but its address takes under a minute. The [guide](docs/guide.md) covers the
rest: more access, your brand, before-and-after comparisons and your own checks.

## With an AI agent

Agents that can run commands on your computer, such as Claude Code, can do the audit for you.
Run this once:

```
everythingwp skill --claude
```

Then ask: *"Audit example.com with everythingwp."* For another agent, use
`everythingwp skill --to FOLDER` with its skills folder. In a plain chat window, paste the
`summary.md` file that every audit makes.

## What it checks

| You have | What gets checked |
| --- | --- |
| The address | Response time, page cache, compression, browser cache, page and image sizes, files that hold the page up, redirects |
| The WordPress dashboard | PHP, memory, database, plugins, themes, scheduled tasks, debug mode, and WordPress's own security results |
| A WordPress login | Part of the above, without saving any pages |
| SSH or a hosting terminal | Server load and memory, disk space, repeated PHP errors, old data in the database |
| A free Google key | Google's speed test, and what real visitors experience |

`everythingwp explain` followed by `site-health`, `login`, `server`, `google-key` or
`custom-checks`
shows the steps for each.

## Your data

Audits are saved on your computer and nowhere else. There's no account and no tracking. Two
things leave your computer only when you choose them:

- With a Google key, Google receives the address of each page you audit.
- If you use an AI agent or paste the summary into a chat, that service sees what you give it.

## Help

- [Guide](docs/guide.md)
- [Contributing](CONTRIBUTING.md). Your own checks, translations and exports are welcome, and
  none of them need Rust.
- [Security](SECURITY.md)
- [Release notes](CHANGELOG.md)

everythingwp is free under the [MIT licence](LICENSE). It isn't affiliated with or endorsed by
WordPress, the WordPress Foundation or Google.
