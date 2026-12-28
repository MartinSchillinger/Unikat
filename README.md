# Unikat

Unikat finds files with identical content, in folders on your computer and in
OneDrive, and removes the copies by rules you set. It also shows which files
one of two folders lacks, and copies or moves them if you want.

**Unikat is at its beginning.** So far it searches two places or one folder and
lists the duplicates by folder. You see which copy the rules keep and can decide
otherwise for each file. What could not be checked is listed with the reason. If
you want OneDrive files compared byte by byte, Unikat first says how much it has
to download. Rule sets can be saved and reused.

With two places, Unikat also compares their folders. Folders belong together if
they have the same path or about half of their files in common; for any other
folder, *Find in target* or *Find in source* looks for its files on the
other side, whatever the folder is called there. Unikat shows which folder has
more files and lists those the other one lacks. You choose which of them are
copied or moved, in both directions. Copies keep their date and never replace a
file: if the name is taken, the copy gets a number. Moving means copying,
checking the copy, and only then deleting the original. What a place cannot take
whole, such as Live Photos whose video would be lost, stays where it is.

Pictures have a small preview in the list, and *Judge one by one* shows the
copies side by side: choose left or right, keep both, skip, or go back, all with
the keyboard as well. If there are more than two copies, the chosen one meets
the next. Nothing is deleted while judging; the verdicts go to the dry run. For
OneDrive, Unikat shows the previews that OneDrive makes and does not download
the pictures. On this computer it shows JPEG, PNG, GIF, BMP, TIFF and WebP, but
not HEIC or RAW. Files without a preview can be judged all the same.

The dry run lists what would happen to which file, and why. Only after that and
one more question Unikat changes anything. Right before deleting a file it checks
that the file and a copy that stays are both there and unchanged; if not, the
file stays, and Unikat says why. Files go to the trash. Where there is none, or
a file does not fit, Unikat names the place, the number and the size, and
deletes for good only if you agree. Each run has a log under *Logs*. If Unikat
was interrupted, it says there what was done and can go on with the rest.

Planned for version 1, on Windows, macOS and Linux, in German and English:

- Compare two places, or find duplicates within one folder. A place is a local
  folder or a folder in OneDrive, read online. Two accounts can be signed in at
  the same time.
- Named rule sets decide what counts as a match and which copy goes. Pictures
  can also be judged one by one, side by side.
- Folders are compared, and files that one of them lacks are copied or moved.

## Structure

| Path | Content |
| --- | --- |
| `crates/unikat-core` | Everything that decides about files. Knows nothing about the user interface. |
| `crates/unikat-desktop` | The app, built with [GPUI](https://gpui-kit.com). |

[CLAUDE.md](CLAUDE.md) has the rules for working on Unikat.

## Building

Unikat needs Rust 1.100 or newer. Install Rust with [rustup](https://rustup.rs);
`rust-toolchain.toml` then selects the right version on the first build.

- **Linux:** `scripts/install-linux-deps.sh` installs the system libraries that
  GPUI needs, with apt, dnf, pacman or zypper. With `--check` it only lists
  what is missing.
- **macOS:** Install Xcode from the App Store (not only the Command Line
  Tools), open it once to accept the licence, then run
  `sudo xcode-select -s /Applications/Xcode.app`.
- **Windows:** Install the
  [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022)
  with the workload "Desktop development with C++".

```sh
cargo run -p unikat-desktop --release
```

## OneDrive

Unikat signs in to private and business accounts in the browser and talks to
Microsoft Graph directly. It asks for the right to read and change the files of
the account (`Files.ReadWrite`). For folders that others have shared, Microsoft
demands the right to all files the account can reach (`Files.ReadWrite.All`), so
Unikat only asks for it when you allow those folders in the settings.

The app needs a registration in [Microsoft Entra](https://entra.microsoft.com)
for "accounts in any organizational directory and personal Microsoft accounts",
with the platform "Mobile and desktop applications" and the redirect address
`http://localhost`. There is none for Unikat yet. To try your own, start Unikat
with its application id in `UNIKAT_MICROSOFT_CLIENT_ID`.

## Install and update

There is no release so far. Each one will have installers on GitHub:

| System | File | Updates |
| --- | --- | --- |
| Windows | `unikat_<version>_<arch>-setup.exe` | automatic |
| macOS | `Unikat_<version>_<arch>.dmg` | automatic |
| Linux | `unikat_<version>_<arch>.AppImage` | automatic |
| Debian 13, Ubuntu 24.04 and newer | `unikat_<version>_<arch>.deb` | download the new package |
| Fedora, RHEL 10, openSUSE | `unikat-<version>-1.<arch>.rpm` | download the new package |

Install the packages with the package manager, so that it adds the libraries
Unikat needs:

```sh
sudo apt install ./unikat_*.deb                            # Debian, Ubuntu
sudo dnf install ./unikat-*.rpm                            # Fedora, RHEL
sudo zypper install --allow-unsigned-rpm ./unikat-*.rpm    # openSUSE
```

The installers are not signed with a developer certificate:

- **Windows:** SmartScreen warns when the setup starts. *More info*, then *Run
  anyway* starts it.
- **macOS:** The first start is blocked. Take the `.dmg` with `aarch64` in its
  name for Apple silicon (M1 and newer), `x64` for Intel, drag Unikat to
  *Applications* and open it there. Close the message, open System Settings ›
  Privacy & Security, scroll down to Security, click *Open Anyway* and confirm.
  This is needed once, not after updates.
  After every update, macOS asks whether Unikat may use what the previous
  version kept in the keychain for your OneDrive accounts. Enter the password
  of your Mac and click *Always Allow*.

Uninstalling leaves the settings and logs where they are, see below.

### Updates

Unikat looks for a new version 10 seconds after start and then every six
hours. It reads `latest.json` from the `updates` release on GitHub and sends
nothing but its own version. A bar at the top offers the new version. Unikat
only downloads it when you want it, checks its signature against the key built
into the program, installs it and restarts. Copies that cannot replace
themselves, such as a `.deb` package or Unikat started from the disk image,
open the download page instead.

The settings show the version and have a button to look for updates now. Set
`UNIKAT_NO_UPDATES=1` to turn the search off; developer builds never look.

## Publishing a release

1. Raise `version` in the workspace `Cargo.toml` and merge that.
2. In GitHub open Actions, Release, *Run workflow* on `main` and tick
   *publish*. Or tag the merge commit, for example
   `git tag v0.2.0 && git push origin v0.2.0`.

The release workflow builds and checks the installers, signs the update
packages and runs the CI workflow on the same commit. Only if all of that
worked, it publishes a pre-release and points the `updates` release at the new
`latest.json`. Started without *publish*, it does the same but publishes
nothing.

The macOS packages do not hold up the others. They join the release once they
are built. If GitHub has no Mac free and cancels them, the workflow `Retry
macOS` starts them again, up to six attempts. After that, open the run and
choose *Re-run failed jobs*.

### The signing key

Unikat installs no update that was not signed with its key, so without one
nothing is published and no copy looks for updates. To make it:

```sh
cargo install cargo-packager --version 0.11.8 --locked
cargo packager signer generate --path unikat-update.key    # asks for a password
```

Put the content of `unikat-update.key` into the repository secret
`CARGO_PACKAGER_SIGN_PRIVATE_KEY` and the password into
`CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD`. The content of
`unikat-update.key.pub` goes into `crates/unikat-desktop/update-key.pub`. Keep
a backup of the key and the password: without them, installed copies can never
be updated again.

### Taking back a bad release

Installed copies only ever move to a higher version, so a bad release is
replaced by a newer one, never by deleting it.

1. Stop it from spreading. Whoever has not updated yet then stays on the last
   good version, here 0.2.0:

   ```sh
   gh release download v0.2.0 --pattern latest.json
   gh release upload updates latest.json --clobber
   ```
2. Fix the problem on `main`, or revert the change that caused it.
3. Raise the version above the bad one and publish as usual.

## Tests

```sh
cargo fmt --all --check
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
scripts/check-start.sh             # Linux: opens the real window on a virtual display
scripts/test-release-scripts.sh    # needs minisign and jq
```

On Windows and macOS, the tests for the real trash are skipped, because they
put a file into yours and take it out again. CI runs them with
`cargo test --workspace --locked -- --ignored real_trash`; on Windows, one of
them needs an administrator.

## Settings and logs

Unikat keeps `settings.json`, the saved rule sets in `rule_sets.json` and the
folders `runs` and `logs` in its data folder: on Linux
`~/.local/share/Unikat`, on Windows `%LOCALAPPDATA%\Unikat`, on macOS
`~/Library/Application Support/Unikat`. `UNIKAT_DATA_DIR` chooses another one.

The settings have the ids and addresses of the OneDrive accounts. What gives
access to them is only in the keychain of the system: Keychain on macOS,
Credential Manager on Windows, and on Linux the Secret Service, such as GNOME
Keyring or KWallet.

`runs` has a file for each time files were deleted, copied or moved: where the
search was, its rules, and the path and fate of every file. They stay until you
delete them and never leave your computer.

In `logs` is what helps with errors. There is one file per day, and seven are kept. Passwords and tokens are
filtered out of every line. A crash is also written as a report to
`logs/crashes`, and Unikat mentions it on the next start. `UNIKAT_LOG` (for
example `UNIKAT_LOG=debug`) overrides the level.

## Licence

[GPL-3.0](LICENSE)
