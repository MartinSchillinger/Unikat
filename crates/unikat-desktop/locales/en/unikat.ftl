app-title = Unikat
not-built-yet = This part is not finished yet.
crash-last-time = Unikat crashed last time. A report is in the folder “logs/crashes” next to Unikat’s data.

sidebar-label = Navigation
searches-title = Searches
searches-none = None yet
search-new = New search
places-title = Places
place-computer = This computer
place-computer-hint = local folders

steps-label = Steps
step-setup = Set up
step-setup-purpose = This is where you choose the places and the rule set for a search.
step-duplicates = Duplicates
step-duplicates-purpose = This is where files with identical content are listed.
step-folders = Compare folders
step-folders-purpose = This is where you see which files one of two folders lacks.
step-dry-run = Dry run
step-dry-run-purpose = This is where you see what would happen before anything does.

rules-title = Rule sets
rules-purpose = This is where you decide what counts as a match and which copy is deleted.

settings-title = Settings
settings-damaged = The settings were damaged and have been reset. The old file is now called “{ $file }”.
settings-unreadable = The settings cannot be read: { $details }
settings-not-saved = This setting only lasts until you quit Unikat. It could not be saved: { $details }

accounts-title = OneDrive accounts
accounts-none = No account yet. You can sign in to private and business accounts, also to several at the same time.
accounts-unknown = { $count ->
    [one] This version of Unikat cannot read one saved account. It stays saved.
   *[other] This version of Unikat cannot read { $count } saved accounts. They stay saved.
}
accounts-unavailable = This version of Unikat is not registered at Microsoft yet and cannot sign in to accounts.
account-personal = OneDrive private
account-business = OneDrive business
account-signed-out = signed out
account-unreachable = cannot be reached
account-add = Add OneDrive account
account-waiting = Sign in in the browser. Unikat is waiting for that.
account-cancel = Cancel
account-copy-link = Copy link
account-check = Check again
account-sign-in-again = Sign in again
account-sign-out = Sign out
account-shared-allow = Allow shared folders
account-shared-hint = Unikat does not search folders here that others have shared. For that, Microsoft demands a right to all files the account can reach.
account-shared-allowed = Shared folders are allowed. The rule set decides whether a search includes them.
account-admin-consent = In this organization, an administrator has to allow Unikat first. The browser shows an error page afterwards, which is fine. Then sign in once more.
account-admin-consent-open = Open page for administrators
account-sign-in-failed = Signing in did not work. { $details }
account-sign-out-failed = The account is still signed in. { $details }
account-error-offline = Microsoft cannot be reached: { $details }
account-error-refused = Microsoft refused: { $details }
account-error-keychain = The system’s keychain cannot be used: { $details }
account-error-signed-out = The account is signed out.
account-error-declined = You did not allow Unikat access in the browser.

appearance-title = Appearance
appearance-system = Same as the system
appearance-light = Light
appearance-dark = Dark
language-title = Language
language-system = Same as the system ({ $name })
about-title = Version and updates
about-version = Version { $version }

update-available = Unikat { $version } is available.
update-install = Update now
update-download = Go to download page
update-later = Later
update-installing = Downloading and installing Unikat { $version }. Unikat restarts afterwards.
update-failed = The update did not work: { $details }
update-retry = Try again
update-check = Check for updates
update-checking = Looking for updates …
update-none = Unikat is up to date.
update-check-failed = Looking for updates did not work: { $details }
update-off = This build of Unikat does not look for updates.
