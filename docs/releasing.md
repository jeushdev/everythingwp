# Making a release

For the maintainer. Nothing here happens by itself: GitHub builds a draft, and a person
publishes it.

## Before the first one

1. Check that the name is still free on [crates.io](https://crates.io/crates/everythingwp).
2. If the repository isn't at `github.com/jeushdev/everythingwp`, change the address in
   `Cargo.toml`, `README.md`, `docs/guide.md` and `.github/ISSUE_TEMPLATE/config.yml`.
3. In the repository's settings, switch on *Private vulnerability reporting* under *Security*.
4. Wait until the *Tests* workflow passes on all three systems.
5. Practise the builds. On the *Actions* page, open *Release* and choose *Run workflow*. It builds
   every download and keeps them with that run for a week, without a tag, a draft or a release.
   The record of where a file was built only works once the repository is public.
6. Practise the whole thing. Push a tag that ends in `-rc.1`, as in step 3 below, and try the draft's Windows
   file on a real computer. Delete the draft and the tag afterwards. Don't practise on
   crates.io, because a version there can never be replaced.

## Each time

1. Set the version in `Cargo.toml`, run `cargo build`, and write the date and changes in
   `CHANGELOG.md`. Change the version in the install line of `README.md` too.
2. Merge that, and wait for the tests.
3. Tag it and push the tag:

   ```
   git tag v0.1.0
   git push origin v0.1.0
   ```

4. The *Release* workflow builds every download, records where it was built, and makes a draft
   on the releases page. Download one and try it.
5. Publish the draft.

   Without a terminal, replace steps 3 to 5: on the releases page, choose *Draft a new release*,
   type the new tag and publish it. The downloads are added a few minutes later.
6. To put it on crates.io too, run `cargo publish --dry-run`, look at the list of files, then run
   `cargo publish`. A version there can never be replaced. Once it's there, the readme can say
   `cargo install everythingwp`.
