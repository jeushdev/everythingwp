# Release notes

## 0.1.0, not released yet

The first version.

- Audits up to five pages of a site from its address alone.
- Reads WordPress's Site Health pages, or signs in once with an application password.
- Collects facts on the hosting server with a script that only reads, by hand or over SSH.
- Uses Google's speed test and visitor data when you add a free key.
- Adds a design section on request, from the same Google test.
- Names the most likely cause of a slow site, how sure it is, and what to fix first.
- Notices pages that are only slow without the cache, only on some visits, or only at the end.
- Names the script or style file that keeps a page blank, also when another style loads it, and
  files that are missing.
- Tells a CDN's old copies apart from the site's own settings.
- Recognises bot checks, also when they pretend to be a normal page.
- Writes a client report and a technical report with your brand.
- Compares two audits, before and after.
- Runs check files that you write yourself.
- Asks questions when you open it, and has a skill file and JSON output for AI agents.
