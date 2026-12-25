# Security

## Reporting a problem

Please don't open a public issue. On this repository's *Security* tab, choose *Report a
vulnerability*. Only the maintainer sees it. Say what you did and what happened. You'll get an
answer within a week.

Only the latest version gets fixes.

## What counts

- A website that can make the program open a private address, run something, or fill the
  computer's memory or disk
- A website that can put working code or links in a report
- A password, key or security code that ends up in a report, a saved audit, a message or a log
- A password sent without encryption, or to another address
- Anything that changes the site being audited, including the server script

## What the program does to stay safe

- It opens only http and https addresses. It refuses private network addresses unless you name
  one yourself, and checks the final numeric address when it connects and after each redirect.
- It limits time, size, redirects and the number of files.
- Reports hold no scripts and tell the browser to load nothing from elsewhere.
- Application passwords are used once and deleted from the site, unless you choose to save one.
  Saved ones go in the computer's own password store.

The Site Health files you save yourself aren't protected by the program. Delete them after use.
