app-title = Unikat
not-built-yet = Dieser Teil ist noch nicht fertig.
crash-last-time = Unikat ist beim letzten Mal abgestürzt. Ein Bericht liegt im Ordner „logs/crashes“ bei den Daten von Unikat.

sidebar-label = Navigation
searches-title = Suchläufe
searches-none = Noch keine
search-new = Neuer Suchlauf
places-title = Orte
place-computer = Dieser Rechner
place-computer-hint = lokale Ordner

steps-label = Schritte
step-setup = Einrichten
step-setup-purpose = Hier wählst du die Orte und das Regelwerk für einen Suchlauf.
step-duplicates = Duplikate
step-duplicates-purpose = Hier stehen die Dateien mit identischem Inhalt.
step-folders = Ordnerabgleich
step-folders-purpose = Hier siehst du, welche Dateien einem von zwei Ordnern fehlen.
step-dry-run = Probelauf
step-dry-run-purpose = Hier steht, was geschehen würde, bevor etwas geschieht.

rules-title = Regelwerke
rules-purpose = Hier legst du fest, was als Treffer zählt und welche Kopie gelöscht wird.

settings-title = Einstellungen
settings-damaged = Die Einstellungen waren beschädigt und sind zurückgesetzt. Die alte Datei heißt jetzt „{ $file }“.
settings-unreadable = Die Einstellungen lassen sich nicht lesen: { $details }
settings-not-saved = Die Einstellung gilt nur, bis du Unikat beendest. Sie ließ sich nicht speichern: { $details }

accounts-title = OneDrive-Konten
accounts-none = Noch kein Konto. Du kannst private Konten und Firmenkonten anmelden, auch mehrere gleichzeitig.
accounts-unknown = { $count ->
    [one] Ein gespeichertes Konto kann diese Version von Unikat nicht lesen. Es bleibt gespeichert.
   *[other] { $count } gespeicherte Konten kann diese Version von Unikat nicht lesen. Sie bleiben gespeichert.
}
accounts-unavailable = Diese Version von Unikat ist noch nicht bei Microsoft registriert und kann keine Konten anmelden.
account-personal = OneDrive privat
account-business = OneDrive Firma
account-signed-out = abgemeldet
account-unreachable = nicht erreichbar
account-add = OneDrive-Konto hinzufügen
account-waiting = Melde dich im Browser an. Unikat wartet darauf.
account-cancel = Abbrechen
account-copy-link = Link kopieren
account-check = Noch einmal prüfen
account-sign-in-again = Erneut anmelden
account-sign-out = Abmelden
account-shared-allow = Freigegebene Ordner erlauben
account-shared-hint = Ordner, die andere freigegeben haben, durchsucht Unikat hier nicht. Dafür verlangt Microsoft ein Recht auf alle Dateien, die das Konto erreicht.
account-shared-allowed = Freigegebene Ordner sind erlaubt. Ob eine Suche sie einbezieht, legt das Regelwerk fest.
account-admin-consent = In dieser Organisation muss ein Administrator Unikat erst erlauben. Danach zeigt der Browser eine Fehlerseite, das ist in Ordnung. Melde dich dann noch einmal an.
account-admin-consent-open = Seite für Administratoren öffnen
account-sign-in-failed = Die Anmeldung hat nicht geklappt. { $details }
account-sign-out-failed = Das Konto ist noch angemeldet. { $details }
account-error-offline = Microsoft ist nicht erreichbar: { $details }
account-error-refused = Microsoft hat abgelehnt: { $details }
account-error-keychain = Der Schlüsselbund des Systems lässt sich nicht nutzen: { $details }
account-error-signed-out = Das Konto ist abgemeldet.
account-error-declined = Du hast Unikat im Browser den Zugriff nicht erlaubt.

appearance-title = Darstellung
appearance-system = Wie das System
appearance-light = Hell
appearance-dark = Dunkel
language-title = Sprache
language-system = Wie das System ({ $name })
about-title = Version und Updates
about-version = Version { $version }

update-available = Unikat { $version } ist verfügbar.
update-install = Jetzt aktualisieren
update-download = Zur Download-Seite
update-later = Später
update-installing = Unikat { $version } wird geladen und installiert. Danach startet Unikat neu.
update-failed = Das Update hat nicht geklappt: { $details }
update-retry = Erneut versuchen
update-check = Nach Updates suchen
update-checking = Suche nach Updates …
update-none = Unikat ist auf dem neuesten Stand.
update-check-failed = Die Suche nach Updates hat nicht geklappt: { $details }
update-off = Diese Ausgabe von Unikat sucht nicht nach Updates.
