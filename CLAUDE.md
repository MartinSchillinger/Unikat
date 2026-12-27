# Rules for working on Unikat

Unikat is a desktop app in Rust that finds duplicate files and deletes the
copies. People point it at their only photos, so deleting or losing a file they
wanted is the worst thing it can do. README.md covers features and building;
this file holds the rules that are easy to miss.

## Files

- **At least one copy of every content stays.** Check right before deleting
  that the copy that stays is still there and unchanged (`Storage::verify`).
- **Never delete or overwrite unseen changes.** Whatever changes a file takes
  the `FileEntry` it was found as. If the file is another one by then, it
  stays, and the user is told.
- **Delete to the trash.** Only where there is none, and only after the user
  agreed for these files, `Storage::delete_forever` may follow. Never fall back
  to it on your own.
- **A file that was not checked is not missing.** What cannot be read or
  compared goes to the list of unchecked files with its reason. If a list is
  incomplete, nothing counts as missing.
- **Source and target can be the same files**: overlapping folders, links, or a
  synchronized folder and its own OneDrive. Then nothing is deleted.
- **Searching and the dry run change nothing**, and do not download files that
  are only in the cloud.
- **Moving is copying, checking the copy, then deleting the original.**

## Data and errors

- **Never only log an error that affects the user's files.** The user has to
  see it, in every language. In the app use the helpers in `toast.rs`.
- **Don't turn an error into "nothing there".** `unwrap_or_default()`, `.ok()`
  and `let _ =` on the result of a disk or server need a reason why the user
  misses nothing. An empty list must mean that the list is empty.
- **Write down what is about to happen before doing it**, so that it is clear
  after a crash what was done and what was not.

## Network

- **Every wait has a time limit**: connecting, signing in and each request.
  Limit the time without progress, so that a large transfer that is still
  running is not cut off.
- **Passwords and tokens belong in the system's keychain** and never go into
  settings, logs or error texts.
- File names, checksums and pictures go to no service other than the OneDrive
  account they belong to.
- Treat everything from a server or a file as untrusted input.

## Structure

- `unikat-core` knows nothing about the user interface. What decides about files
  belongs there.
- Files are reached through the `Storage` trait only, so that everything works
  for this computer and for OneDrive. `storage::memory` (feature
  `test-support`) stands in for both in tests.
- User-visible text goes into every language in `locales/`; a test fails if one
  lacks it.
- Every control has an accessible name and works with the keyboard. Clickable
  elements Unikat draws itself need `.pressable(cx)`.
- The source is always blue and the target always orange, from
  `theme::side_colors`. Color is never the only sign.
- Code must keep building on Windows, macOS and Linux.

## Tests

- A bug fix starts with a test that fails without the fix.
- A new feature also gets tests for what goes wrong: files that change or go in
  between, missing permissions, a server that stops answering, and quitting
  halfway, as far as they apply.
- Tests never touch the user's own files, settings or trash.
- Before pushing, run what CI runs; README.md lists it under "Tests".
- macOS is tested by a workflow of its own. If GitHub had no Mac free, say in
  the pull request that it was not tested there.
- Say in the pull request what was not tested, for example on real Windows or
  with a real OneDrive account.

## Pull requests

- Code comments, commits and pull requests are in English.
- One topic per pull request, always against `main` and assigned to Martin.
  Martin merges.
- This repository is public. Report security problems to Martin privately, and
  keep the details out of issues, pull requests and commits until a release
  with the fix is out.
- Update README.md when a feature it describes changes.
