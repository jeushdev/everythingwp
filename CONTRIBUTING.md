# Contributing

Thank you for helping. Three kinds of help need no Rust at all:

- **A check of your own.** Write it in a text file, try it, and share it in an issue. Run
  `everythingwp explain custom-checks` to see how.
- **Better wording, or a translation.** The words people read are in `src/checks.rs`,
  `src/cause/` and `src/report/`. For a translation, open an issue first so we can agree on
  how to store it.
- **A Site Health export that was read wrongly.** Take out the site's address, names, email
  addresses and folder paths first. Never share the saved Status page itself, because it holds
  security codes. Paste only the part that went wrong.

A result that names the wrong cause is the most useful report of all. Use the "Wrong result"
issue form.

## Building it

Install [Rust](https://rustup.rs), then:

```
cargo run -- audit example.com
cargo test
cargo clippy --all-targets
cargo fmt
```

GitHub runs the same checks on Windows, macOS and Linux for every pull request.

## How the code is arranged

Facts go one way, from collecting to reporting:

1. `src/collect/` gathers facts from the address, the dashboard, a login, the server or Google.
2. `src/facts.rs` holds them. Every fact says where it came from.
3. `src/checks.rs` turns facts into results with a value, a source and a limit.
4. `src/cause.rs` decides what explains the slowness. `weigh` in `src/cause.rs` asks one question after
   another, and each question has a file in `src/cause/`.
5. `src/report/` writes it down. Reports never work anything out.

`src/net/` makes every request, and refuses private network addresses even after a redirect.

`tests/program/` runs the whole program against small web servers: sites with a known answer,
sites that misbehave, the WordPress login with its password, and every other command. A wrong
result gets a test there first, one that fails before the fix.

To see whether the tests of the checks and the cause rules notice a broken rule, install
[cargo-mutants](https://mutants.rs) and run `cargo mutants -f src/checks.rs -- --lib`. A missed
`>` that became `>=` is fine. Anything else needs a test.

## Rules the code keeps

- It never changes a site.
- "Likely" needs a measurement and a matching setting. One of them alone is "possible".
- A limit says whose it is. If it's ours, the report says so.
- Text from a website is untrusted. Clean it with `text::clean`, and keep it out of the summary
  and the short JSON result.
- Passwords and keys never go in arguments, logs, errors or saved files.
- Words are plain. Someone who has never opened a terminal should understand the report.

## Trying it on a real WordPress

`practice/practice.sh` sets up a local WordPress on Linux and switches faults on and off.
`practice/check.sh` then runs every comparison: `practice/browser.mjs` opens pages in real Chrome
and fails when the audit says something else, `practice/truth.py` does the same against WordPress
itself, `practice/login.py` signs in and looks where the password went, and `practice/matrix.py` checks that each fault is found and that a healthy site stays clean. A new
check needs a fault there, and a test that the healthy site doesn't trigger it.

## Pull requests

Keep each one to a single change, and say how you tried it. By sending one you agree that it's
released under the [MIT licence](LICENSE). Please follow the
[code of conduct](CODE_OF_CONDUCT.md).
