# Unikat

Unikat finds files with identical content, in folders on your computer and in
OneDrive, and removes the copies by rules you set. It also shows which files
one of two folders lacks, and copies or moves them if you want.

**Unikat is at its beginning.** So far there is the window with its
navigation, the settings for language and appearance, signing in to OneDrive
accounts, and the core that the search will build on. The core can already
list, check and delete files, but nothing in the window uses that yet.

Planned for version 1, on Windows, macOS and Linux, in German and English:

- Compare two places, or find duplicates within one folder. A place is a local
  folder or a folder in OneDrive, read online. Two accounts can be signed in at
  the same time.
- Named rule sets decide what counts as a match and which copy goes. Pictures
  can also be judged one by one, side by side.
- A dry run lists what would happen before anything does.
- Deleted files go to the trash. Where there is none, Unikat asks first.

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

## Tests

```sh
cargo fmt --all --check
RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
scripts/check-start.sh    # Linux: opens the real window on a virtual display
```

On Windows and macOS, the tests for the real trash are skipped, because they
put a file into yours and take it out again. CI runs them with
`cargo test --workspace --locked -- --ignored real_trash`; on Windows, one of
them needs an administrator.

## Settings and logs

Unikat keeps `settings.json` and the folder `logs` in its data folder: on Linux
`~/.local/share/Unikat`, on Windows `%LOCALAPPDATA%\Unikat`, on macOS
`~/Library/Application Support/Unikat`. `UNIKAT_DATA_DIR` chooses another one.

The settings have the ids and addresses of the OneDrive accounts. What gives
access to them is only in the keychain of the system: Keychain on macOS,
Credential Manager on Windows, and on Linux the Secret Service, such as GNOME
Keyring or KWallet.

There is one log file per day, and seven are kept. Passwords and tokens are
filtered out of every line. A crash is also written as a report to
`logs/crashes`, and Unikat mentions it on the next start. `UNIKAT_LOG` (for
example `UNIKAT_LOG=debug`) overrides the level.

## Licence

[GPL-3.0](LICENSE)
