app-title = Unikat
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
step-duplicates = Duplicates
step-duplicates-purpose = This is where files with identical content are listed.
step-folders = Compare folders
step-folders-purpose = Here you see which files one of two folders lacks, and can copy or move them.
step-dry-run = Dry run
step-dry-run-purpose = This is where you see what would happen before anything does.

rules-title = Rule sets
rules-purpose = This is where you decide what counts as a match and which copy is deleted.

rules-one = Rule set
rules-none = None yet
rules-new = New rule set
rules-name = Name of the rule set
rules-name-placeholder = For example “Tidy up photos”
rules-save = Save
rules-save-as = Save as …
rules-save-new = Save as new
rules-unsaved = Changed, not saved
rules-discard = Discard changes
rules-discard-title = Discard changes?
rules-discard-text = You changed the rule set but did not save it.
rules-delete = Delete
rules-delete-title = Delete “{ $name }”?
rules-delete-text = The rule set will be gone. This does not affect your files.
rules-no-name = Give the rule set a name.
rules-name-taken = There already is a rule set “{ $name }”. Choose another name.
rules-changed = “{ $name }” was changed or deleted somewhere else meanwhile. Your change was not applied. Save your version under another name, or discard it.
rules-not-saved = The rule sets could not be changed: { $details }
rules-damaged = The file with the rule sets was damaged. Unikat starts a new one, and the old one is now called “{ $file }”.
rules-unreadable = The saved rule sets cannot be read: { $details }
rules-one-unreadable = This version of Unikat does not understand the rule set “{ $name }” and therefore does not use it. It stays saved. ({ $details })

matches-title = What counts as a match?
matches-text = Only files with identical content. Name and date do not matter.
files-title = File types
files-all = All files
files-images = Only pictures
files-images-videos = Pictures and videos
min-size-title = Minimum size
min-size-none = None
size-bytes = { $size } bytes
size-kb = { $size } KB
size-mb = { $size } MB
excluded-title = Excluded folders
excluded-add = Exclude
excluded-remove = Stop excluding “{ $folder }”
folder-below-placeholder = For example “Pictures/Screenshots”
folder-not-below = The folder has to be below the searched one. Only write the part after it, for example “Pictures/Screenshots”.
folder-pick = Choose
folder-name-unreadable = The name of this folder has characters that Unikat cannot read.
file-dialog-failed = The dialog could not be opened: { $details }
shared-folders = Search OneDrive folders shared with me
check-title = How thorough with OneDrive?
check-checksum = Checksum and size
check-checksum-hint = Fast, without a download
check-bytes = Also byte by byte
check-bytes-hint = Downloads matches. Unikat says how much beforehand.
delete-title = Where to delete?
delete-title-two = Where to delete when you compare two places?
delete-source = In the source
delete-target = In the target
delete-ask = I decide for every match
delete-ask-hint = Left or right, one after the other
keep-title = Which copy stays?
keep-title-one = Which copy stays within a single folder?
keep-oldest = The oldest file
keep-newest = The newest file
keep-folder = The one in the preferred folder
keep-folder-missing = Name the preferred folder in which the copy stays.
keep-ask = I decide for every match
dry-run-first = Dry run first
dry-run-first-hint = Only shows what would happen at first
means-title = This means
means-delete-source = If something is in both places, the copies in the source are deleted. Those in the target stay. If only one place has it several times, you decide.
means-delete-target = If something is in both places, the copies in the target are deleted. Those in the source stay. If only one place has it several times, you decide.
means-delete-ask = When two places are compared, you decide for every match which copy stays.
means-keep-oldest = Of identical files in a folder, the oldest stays and the others are deleted. If none is clearly the oldest, you decide.
means-keep-newest = Of identical files in a folder, the newest stays and the others are deleted. If none is clearly the newest, you decide.
means-keep-folder = Of identical files, the one in “{ $folder }” stays and the others are deleted. If none or more than one is there, you decide.
means-keep-ask = Within a single folder, you decide for every match which copy stays.
means-trash = Deleted files go to the trash. Where there is none, Unikat asks first.

kind-title = Kind of search
kind-two = Compare two places
kind-one = Search one folder
side-source = Source
side-target = Target
side-folder = Folder
place-location = Place
place-folder = Folder
place-folder-placeholder = No folder chosen yet
place-computer-info = Network drives too. Subfolders are searched as well.
place-missing = Choose a folder.
place-not-absolute = Enter the full path, or choose the folder.
place-gone = This folder does not exist.
place-no-folder = This is a file and not a folder.
place-forbidden = Unikat may not read this folder.
place-unreadable = This folder cannot be read. Is the drive connected?
place-no-answer = The folder does not answer. Is the drive connected?
folder-picker-title = Choose a folder in OneDrive
folder-picker-top = OneDrive
folder-picker-loading = Loading folders …
folder-picker-none = No more folders
folder-picker-choose = Choose this folder
place-whole-onedrive = All of OneDrive
place-onedrive-info = Subfolders are searched as well.
place-not-in-onedrive = Write the folder as it is in OneDrive, for example “Pictures/2024”.
place-not-own-folder = This is not a folder of this account, but a file or a shared folder. Shared folders are searched together with the folder their shortcut is in, if the rule set includes them.
place-signed-out = This account is signed out. Sign in again in the settings.
place-account-gone = The chosen account is gone. Choose another place.
place-shared-not-allowed = The rule set includes folders others have shared with you. Allow that for this account in the settings, or clear the checkbox in the rule set.
places-swap = Swap source and target
places-overlap = Source and target are the same folder, or one is inside the other. To find duplicates in it, choose “Search one folder” above.
search-start = Start search
search-changes-nothing = The search itself changes nothing.
cancel = Cancel

search-title = { $source } and { $target }
search-listing = Looking for files …
search-listed = { $name }: { $count ->
    [one] 1 file found
   *[other] { $count } files found
}
search-comparing = Comparing contents …
search-compared = { $done } of { $total } read
search-cancel = Cancel the search
search-again = Search again
search-failed = The search could not start: { $details }
search-synced-unknown = Unikat cannot tell which folders on this computer are synchronized with OneDrive. A file could then be its own copy, so the search does not start. ({ $details })
search-replace-title = Start a new search?
search-replace-text = What you decided about the last result will be lost. Your files are not affected.

found-no-search = Start a search under “Set up” first.
found-redundant = taken up twice
found-show = Show
found-all = All duplicates
found-open = To decide
found-unchecked = Not checked
found-folders = Folders with duplicates
found-folder-filter = Filter folders
found-no-folders = No folders
found-top = Top folder
found-duplicates-count = { $count } duplicate, { $size }
found-same-only = Nothing to delete
found-open-count = { $count } to decide
found-file = File
found-folder = Folder
found-reason = Reason
found-copies = Copies
found-keeps = Stays
found-trash = Trash
found-deletes = Will be deleted
found-ask = Keep?
found-shared = Shared by others
found-keep-all = Keep all
found-keep-also = Keep as well
found-reset = Reset
found-not-here = Not here
found-decided = Decided by you
found-no-rule = No rule covers this, so you decide.
found-same-file = This is one and the same file. Unikat deletes nothing here.
found-unconfirmed = Not compared byte by byte yet. Until then, Unikat deletes nothing here.
found-rule-source = Rule: delete in the source. Exceptions only apply to the single file.
found-rule-target = Rule: delete in the target. Exceptions only apply to the single file.
found-rule-oldest = Rule: the oldest file stays. Exceptions only apply to the single file.
found-rule-newest = Rule: the newest file stays. Exceptions only apply to the single file.
found-rule-folder = Rule: the file in “{ $folder }” stays. Exceptions only apply to the single file.
found-rule-ask = Rule: you decide about every match.
found-hint = Click a copy to keep it, the others will be deleted. Nothing has been deleted so far.
found-dry-run = Show the dry run
found-judge = Judge one by one
found-none = Unikat found no duplicates.
found-none-open = There is nothing to decide.
found-unchecked-text = Unikat could not compare these files and folders. They stay as they are.
found-unchecked-none = Unikat checked everything.
found-synced = One place is synchronized with the other, or could be. What is deleted in one disappears from the other as well. So Unikat deletes nothing in this search.
found-incomplete = { $name } was not searched to the end, so duplicates may be missing: { $details }
found-unknown-exclusions = These excluded folders are not here: { $details }. Are they spelled correctly?
found-download = { $count ->
    [one] To compare byte by byte, Unikat downloads 1 file of { $size }. It is not saved.
   *[other] To compare byte by byte, Unikat downloads { $count } files of { $size }. They are not saved.
}
found-download-start = Download and compare
found-download-stop = Stop comparing
found-download-failed = Comparing byte by byte did not work: { $details }
found-locked = This result has already been carried out and can no longer be changed. Start a new search to see how things are now.

folders-searching = The search is still running. After that you see here what which folder lacks.
folders-one-place = This needs two places. Choose a source and a target under “Set up”.
folders-none = Neither place has files that the rule set includes.
folders-none-shown = There are no folders here.
folders-same-place = The two places overlap or are synchronized with each other. So Unikat copies and moves nothing here.
folders-incomplete = { $name } was not searched to the end. So what was not found there does not count as missing: { $details }
folders-all = All folders { $count }
folders-different = Different { $count }
folders-alone = No counterpart { $count }
folders-list = Folders
folders-files = Files
folders-result = Result
folders-count = { $count ->
    [one] 1 file
   *[other] { $count } files
}
folders-same = The same
folders-source-more = Source has { $count } more
folders-target-more = Target has { $count } more
folders-other-files = Different files
folders-not-sure = Not everything checked
folders-no-counterpart = No counterpart found
folders-new-folder = No counterpart found. What you copy or move goes to the folder “{ $folder }” here.
folders-common = { $count } of them on both sides
folders-find-target = Find in target …
folders-find-source = Find in source …
folders-missing-target = { $count ->
    [one] One file is missing in the target
   *[other] { $count } files are missing in the target
}
folders-missing-source = { $count ->
    [one] One file is missing in the source
   *[other] { $count } files are missing in the source
}
folders-elsewhere-target = { $count ->
    [one] One file is in another folder of the target
   *[other] { $count } files are in another folder of the target
}
folders-elsewhere-source = { $count ->
    [one] One file is in another folder of the source
   *[other] { $count } files are in another folder of the source
}
folders-unclear-target = { $count ->
    [one] One file may be in the target among what Unikat could not check
   *[other] { $count } files may be in the target among what Unikat could not check
}
folders-unclear-source = { $count ->
    [one] One file may be in the source among what Unikat could not check
   *[other] { $count } files may be in the source among what Unikat could not check
}
folders-unchecked = { $count ->
    [one] Unikat could not check something in this folder. You see why under “Duplicates”.
   *[other] Unikat could not check { $count } files or folders here. You see why under “Duplicates”.
}
folders-nothing-missing = Nothing from here is missing on the other side.
folders-select-all = Select all
folders-copy = Copy
folders-move = Move
folders-copies-marked = { $count ->
    [one] 1 copy marked
   *[other] { $count } copies marked
}
folders-moves-marked = { $count ->
    [one] 1 file marked to be moved
   *[other] { $count } files marked to be moved
}
folders-will-copy = will be copied
folders-will-move = will be moved
folders-will-go = will be deleted as a duplicate
folders-hint = Files that are there are never overwritten. Nothing has been transferred so far.
folders-find-title-target = Find folder in target
folders-find-title-source = Find folder in source
folders-find-text = Unikat looks for “{ $name }” by the contents of the { $count ->
    [one] one file
   *[other] { $count } files
} in it, not only by its name.
folders-find-none = None of these files is there, and no folder has that name.
folders-find-common = { $common } of { $count } files in common
folders-find-name-only = Only the name is the same, no files in common
folders-find-more = { $count ->
    [one] One more folder has less in common.
   *[other] { $count } more folders have less in common.
}
folders-find-choose = Compare this folder

judge-title = Which one stays? Picture { $number } of { $total }
judge-title-file = Which one stays? File { $number } of { $total }
judge-keep-left = Keep left
judge-keep-right = Keep right
judge-keep-both = Keep both
judge-keep-all = Keep all { $count }
judge-skip = Skip
judge-undo = Undo
judge-undo-last = Take back the last verdict
judge-details = { $name }, { $size }, changed on { $date }
judge-hint-two = Both files are identical. You choose which of them stays.
judge-hint-first = There are { $count } copies of this file. Your choice then meets the next one.
judge-hint-next = There are { $count } copies of this file. Your choice is on the left, the next copy on the right.
judge-hint-last = There are { $count } copies of this file. Your choice is on the left, the last copy on the right.
judge-strip = History
judge-word-now = now
judge-word-one = chosen
judge-word-all = all
judge-word-open = open
judge-done = Done
judge-done-title = { $count ->
    [one] Went through one file
   *[other] Went through all { $count } files
}
judge-sum-source = { $count ->
    [one] 1 stays in the source
   *[other] { $count } stay in the source
}
judge-sum-target = { $count ->
    [one] 1 stays in the target
   *[other] { $count } stay in the target
}
judge-sum-one = { $count ->
    [one] 1 keeps one copy
   *[other] { $count } keep one copy each
}
judge-sum-all = { $count ->
    [one] 1 keeps all copies
   *[other] { $count } keep all copies
}
judge-sum-open = { $count ->
    [one] 1 is still open
   *[other] { $count } are still open
}
judge-nothing-deleted = Nothing is deleted until you agree after the dry run.
judge-next-folder = Go on with “{ $folder }”

preview-loading = Loading the picture …
preview-none = Unikat cannot show this format.
preview-changed = This file was changed or deleted since the search.
preview-failed = The picture could not be loaded: { $details }
preview-retry = Try again

reason-placeholder = Only in the cloud and not on this computer
reason-no-checksum = OneDrive gives no checksum
reason-name = The name has characters that Unikat cannot handle safely
reason-shared = Shared by others, which the rule set leaves out
reason-changed = Changed during the search
reason-link = A link, which Unikat does not follow
reason-excluded = Left out by the rule set
reason-photo-library = Library of the Photos app. Deleting inside could damage it.
reason-unreadable = Cannot be read: { $details }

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

plan-banner = This is a dry run. No file has been changed yet. This is what would happen:
plan-trash = to the trash
plan-forever = delete for good
plan-copy = copy
plan-move = move
plan-untouched = left alone
plan-open = { $count } still to decide
plan-filters = Show
plan-show-all = All { $count }
plan-show-deleted = Delete { $count }
plan-show-transferred = Copy and move { $count }
plan-show-untouched = Left alone { $count }
plan-nothing = There is nothing to do: the search found no duplicates, and nothing is marked to be copied or moved.
plan-list = Files
plan-column-what = Action
plan-column-file = File
plan-column-place = Place
plan-column-stays = What stays
plan-column-why = Reason
plan-column-bytes = Size in bytes
plan-more-copies = { $count ->
    [one] and one more
   *[other] and { $count } more
}
plan-what-trash = Trash
plan-what-forever = Delete for good
plan-what-copy = Copy
plan-what-move = Move
plan-what-untouched = Left alone
plan-stays-unchanged = unchanged
plan-stays-all = all { $count } copies
plan-why-open = Still to decide
plan-why-same-file = The same file, not a copy
plan-why-unconfirmed = Not compared byte by byte yet
plan-why-missing-target = Missing in the target
plan-why-missing-source = Missing in the source
plan-why-renamed = New name: { $name }
plan-why-move-forever = The original is deleted for good
plan-by-rule = Rule
plan-by-user = Your decision
plan-save = Save list …
plan-file-name = Unikat dry run
plan-run = Run …

run-trash-title = { $count ->
    [one] Move one file to the trash?
   *[other] Move { $count } files to the trash?
}
run-trash-agree = Move to trash
run-title = Run the plan?
run-agree = Run
run-copy-text = { $count ->
    [one] “{ $name }” gets one copy ({ $size }).
   *[other] “{ $name }” gets { $count } copies ({ $size }).
}
run-move-text = { $count ->
    [one] One file ({ $size }) is moved to “{ $name }”. The original goes only after the copy was checked.
   *[other] { $count } files ({ $size }) are moved to “{ $name }”. Each original goes only after its copy was checked.
}
run-transfer-checks = No file is overwritten. If a name is taken by then, the copy gets a number.
run-trash-text = { $count ->
    [one] “{ $name }”: one file ({ $size }) goes to the trash.
   *[other] “{ $name }”: { $count } files ({ $size }) go to the trash.
}
run-trash-local = You can take them back from the trash of this computer.
run-trash-personal = You can take them back for 30 days in the browser, from the recycle bin of OneDrive.
run-trash-business = You can take them back for 93 days in the browser, from the recycle bin of OneDrive, unless your administrator chose otherwise.
run-forever-title = There is no trash here
run-forever-text = { $count ->
    [one] “{ $name }”: Unikat can only delete for good here. One file ({ $size }) would be gone at once and could not be taken back.
   *[other] “{ $name }”: Unikat can only delete for good here. { $count } files ({ $size }) would be gone at once and could not be taken back.
}
run-refused-title = The trash does not take everything
run-refused-text = { $count ->
    [one] “{ $name }”: The trash did not take one file ({ $size }), because it is too large or there is no trash there. The file is still there. If you delete it for good, it is gone at once and cannot be brought back.
   *[other] “{ $name }”: The trash did not take { $count } files ({ $size }), because they are too large or there is no trash there. The files are still there. If you delete them for good, they are gone at once and cannot be brought back.
}
run-forever-copies = An identical copy of each of these files stays.
run-forever-agree = { $count ->
    [one] Delete one file for good
   *[other] Delete { $count } files for good
}
run-forever-agree-all = { $count ->
    [one] Run and delete one file for good
   *[other] Run and delete { $count } files for good
}
run-forever-ask = { $count ->
    [one] Delete one file for good …
   *[other] Delete { $count } files for good …
}
run-shared-text = { $count ->
    [one] One file belongs to others who shared it with you. It disappears for them, too.
   *[other] { $count } files belong to others who shared them with you. They disappear for them, too.
}
run-checks = Before each file is deleted, Unikat checks again that the file and a copy that stays are there and unchanged.
run-preparing = Unikat is getting ready …
run-working = Unikat is working
run-stopping = Unikat is stopping
run-progress = { $done } of { $total } files
run-left-so-far = { $count ->
    [one] It did not work with one file. You will see why at the end.
   *[other] It did not work with { $count } files. You will see why at the end.
}
run-keep-open = Keep Unikat open until then. Everything that happens is in the log.
run-stop = Stop
run-go-on = { $count ->
    [one] Go on with one file
   *[other] Go on with { $count } files
}
run-back = Back to the dry run
run-not-started = Nothing was changed
run-synced = The two places are synchronized with each other by now. What is deleted in one disappears from the other, too. So Unikat changes nothing here.
run-log-failed = The log cannot be written or read. Without a log, Unikat changes nothing. ({ $details })
run-place-failed = A place cannot be reached. Is the drive connected? ({ $details })
run-full = There is not enough space for “{ $file }”. Free some at the other place or, if Unikat copies from OneDrive, on this computer. Then you can go on.
run-busy = Unikat is still working on your files. After that you can search again.
run-update-waits = The update waits until Unikat has finished with your files.
run-update-first = Unikat is installing an update and restarts after that. Run the plan then.
run-quit-title = Unikat is working
run-quit-text = Unikat stops as soon as no file is half done, and then quits. You can go on with the rest later under “Logs”.
run-quit-agree = Stop and quit

logs-title = Logs
logs-purpose = For every run, this says what was deleted, copied and moved, what was not, and why.
logs-none = No log yet. There will be one as soon as Unikat deletes, copies or moves files.
logs-interrupted = Unikat was interrupted while working on your files. Under “Logs” you can see what was done and go on with the rest.
log-reading = Reading …
log-back = All logs
log-unreadable = “{ $file }” cannot be read: { $details }
log-interrupted = interrupted
log-count-deleted = { $count } deleted
log-count-copied = { $count } copied
log-count-moved = { $count } moved
log-count-left = { $count } not done
log-count-open = { $count } open
log-result-done = Done
log-result-but = { $count ->
    [one] Done, except for one file
   *[other] Done, except for { $count } files
}
log-result-open = { $count ->
    [one] Stopped, one file is still open
   *[other] Stopped, { $count } files are still open
}
log-result-interrupted = Interrupted
log-times = { $name }, { $started } to { $ended }
log-started = { $name }, started { $started }
log-ended-early = The run ended early: { $details }
log-trashed-total = in the trash
log-deleted-total = deleted for good
log-copied-total = copied
log-moved-total = moved
log-stayed-total = copied, original still there
log-left-total = not done
log-open-total = still open
log-show-left = Not done { $count }
log-column-what = Result
log-open = Open
log-unclear = Unclear
log-unclear-why = Unikat was interrupted here. It checks the file when you go on.
log-trashed = In the trash
log-deleted = Deleted for good
log-presumed-why = Most likely deleted right before the interruption
log-copied = Copied
log-moved = Moved
log-stayed = Only copied
log-not-copied = Not copied
log-not-moved = Not moved
log-original-trashed = The original is in the trash
log-original-deleted = The original is deleted for good
log-left = Not deleted
log-why-changed = Changed since the search
log-why-gone = Was gone already
log-why-no-copy = No unchanged copy is left
log-why-same-file = The same file as the copy
log-why-no-trash = The trash does not take it
log-why-not-whole = OneDrive does not hand out the whole file. Live Photos would lose their video, so the original stays.
log-why-altered = OneDrive changed the copy “{ $name }” when it stored it. It is there, and the original stays.
log-why-failed = Error: { $details }
log-save = Save log …
log-file-name = Unikat log
log-save-failed = The file could not be saved: { $details }
