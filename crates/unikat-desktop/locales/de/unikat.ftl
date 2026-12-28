app-title = Unikat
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
step-duplicates = Duplikate
step-duplicates-purpose = Hier stehen die Dateien mit identischem Inhalt.
step-folders = Ordnerabgleich
step-folders-purpose = Hier siehst du, welche Dateien einem von zwei Ordnern fehlen, und kannst sie kopieren oder verschieben.
step-dry-run = Probelauf
step-dry-run-purpose = Hier steht, was geschehen würde, bevor etwas geschieht.

rules-title = Regelwerke
rules-purpose = Hier legst du fest, was als Treffer zählt und welche Kopie gelöscht wird.

rules-one = Regelwerk
rules-none = Noch keine
rules-new = Neues Regelwerk
rules-name = Name des Regelwerks
rules-name-placeholder = Zum Beispiel „Fotos aufräumen“
rules-save = Speichern
rules-save-as = Speichern unter …
rules-save-new = Als neues speichern
rules-unsaved = Geändert, nicht gespeichert
rules-discard = Änderungen verwerfen
rules-discard-title = Änderungen verwerfen?
rules-discard-text = Du hast das Regelwerk geändert, aber nicht gespeichert.
rules-delete = Löschen
rules-delete-title = „{ $name }“ löschen?
rules-delete-text = Das Regelwerk ist danach weg. Deine Dateien betrifft das nicht.
rules-no-name = Gib dem Regelwerk einen Namen.
rules-name-taken = Es gibt schon ein Regelwerk „{ $name }“. Wähle einen anderen Namen.
rules-changed = „{ $name }“ wurde inzwischen an anderer Stelle geändert oder gelöscht. Deine Änderung wurde nicht übernommen. Speichere deine Fassung unter einem anderen Namen oder verwirf sie.
rules-not-saved = Die Regelwerke ließen sich nicht ändern: { $details }
rules-damaged = Die Datei mit den Regelwerken war beschädigt. Unikat beginnt eine neue, die alte heißt jetzt „{ $file }“.
rules-unreadable = Die gespeicherten Regelwerke lassen sich nicht lesen: { $details }
rules-one-unreadable = Diese Version von Unikat versteht das Regelwerk „{ $name }“ nicht und verwendet es deshalb nicht. Es bleibt gespeichert. ({ $details })

matches-title = Was zählt als Treffer?
matches-text = Nur Dateien mit identischem Inhalt. Name und Datum spielen keine Rolle.
files-title = Dateitypen
files-all = Alle Dateien
files-images = Nur Bilder
files-images-videos = Bilder und Videos
min-size-title = Mindestgröße
min-size-none = Keine
size-bytes = { $size } Byte
size-kb = { $size } KB
size-mb = { $size } MB
excluded-title = Ausgeschlossene Ordner
excluded-add = Ausschließen
excluded-remove = „{ $folder }“ nicht mehr ausschließen
folder-below-placeholder = Zum Beispiel „Bilder/Bildschirmfotos“
folder-not-below = Der Ordner muss unterhalb des durchsuchten liegen. Schreib nur den Teil dahinter, zum Beispiel „Bilder/Bildschirmfotos“.
folder-pick = Wählen
folder-name-unreadable = Der Name dieses Ordners enthält Zeichen, die Unikat nicht lesen kann.
file-dialog-failed = Die Auswahl ließ sich nicht öffnen: { $details }
shared-folders = Mit mir geteilte OneDrive-Ordner durchsuchen
check-title = Wie gründlich bei OneDrive?
check-checksum = Prüfsumme und Größe
check-checksum-hint = Schnell, ohne Download
check-bytes = Zusätzlich Byte für Byte
check-bytes-hint = Lädt Treffer herunter. Unikat nennt vorher die Datenmenge.
delete-title = Wo wird gelöscht?
delete-title-two = Wo wird gelöscht, wenn du zwei Orte vergleichst?
delete-source = In der Quelle
delete-target = Im Ziel
delete-ask = Ich entscheide bei jedem Treffer
delete-ask-hint = Links oder rechts, eins nach dem anderen
keep-title = Welche Kopie bleibt?
keep-title-one = Welche Kopie bleibt in einem einzelnen Ordner?
keep-oldest = Die älteste Datei
keep-newest = Die neueste Datei
keep-folder = Die im bevorzugten Ordner
keep-folder-missing = Nenne den bevorzugten Ordner, in dem die Kopie bleibt.
keep-ask = Ich entscheide bei jedem Treffer
dry-run-first = Erst als Probelauf
dry-run-first-hint = Zeigt zuerst nur, was passieren würde
means-title = Das bedeutet
means-delete-source = Liegt ein Inhalt an beiden Orten, werden die Kopien in der Quelle gelöscht. Die im Ziel bleiben. Liegt er nur an einem Ort mehrfach, entscheidest du.
means-delete-target = Liegt ein Inhalt an beiden Orten, werden die Kopien im Ziel gelöscht. Die in der Quelle bleiben. Liegt er nur an einem Ort mehrfach, entscheidest du.
means-delete-ask = Beim Vergleich zweier Orte entscheidest du bei jedem Treffer, welche Kopie bleibt.
means-keep-oldest = Von gleichen Dateien in einem Ordner bleibt die älteste, die anderen werden gelöscht. Gibt es keine eindeutig älteste, entscheidest du.
means-keep-newest = Von gleichen Dateien in einem Ordner bleibt die neueste, die anderen werden gelöscht. Gibt es keine eindeutig neueste, entscheidest du.
means-keep-folder = Von gleichen Dateien bleibt die in „{ $folder }“, die anderen werden gelöscht. Liegt dort keine oder mehr als eine, entscheidest du.
means-keep-ask = In einem einzelnen Ordner entscheidest du bei jedem Treffer, welche Kopie bleibt.
means-trash = Gelöschtes kommt in den Papierkorb. Wo es keinen gibt, fragt Unikat vorher.

kind-title = Art der Suche
kind-two = Zwei Orte vergleichen
kind-one = Einen Ordner durchsuchen
side-source = Quelle
side-target = Ziel
side-folder = Ordner
place-location = Ort
place-folder = Ordner
place-folder-placeholder = Noch kein Ordner gewählt
place-computer-info = Auch auf Netzlaufwerken. Unterordner werden mit durchsucht.
place-missing = Wähle einen Ordner.
place-not-absolute = Gib den vollständigen Pfad an oder wähle den Ordner aus.
place-gone = Diesen Ordner gibt es nicht.
place-no-folder = Das ist eine Datei und kein Ordner.
place-forbidden = Unikat darf diesen Ordner nicht lesen.
place-unreadable = Dieser Ordner lässt sich nicht lesen. Ist das Laufwerk verbunden?
place-no-answer = Der Ordner antwortet nicht. Ist das Laufwerk verbunden?
folder-picker-title = Ordner in OneDrive wählen
folder-picker-top = OneDrive
folder-picker-loading = Ordner werden geladen …
folder-picker-none = Keine weiteren Ordner
folder-picker-choose = Diesen Ordner wählen
place-whole-onedrive = Das ganze OneDrive
place-onedrive-info = Unterordner werden mit durchsucht.
place-not-in-onedrive = Schreib den Ordner so, wie er in OneDrive liegt, zum Beispiel „Bilder/2024“.
place-not-own-folder = Das ist kein eigener Ordner dieses Kontos, sondern eine Datei oder ein geteilter Ordner. Geteilte Ordner werden mit dem Ordner durchsucht, in dem ihre Verknüpfung liegt, wenn das Regelwerk sie einbezieht.
place-signed-out = Dieses Konto ist abgemeldet. Melde dich in den Einstellungen erneut an.
place-account-gone = Das gewählte Konto ist nicht mehr da. Wähle einen anderen Ort.
place-shared-not-allowed = Das Regelwerk bezieht Ordner ein, die andere mit dir geteilt haben. Erlaube das für dieses Konto in den Einstellungen, oder nimm den Haken im Regelwerk weg.
places-swap = Quelle und Ziel tauschen
places-overlap = Quelle und Ziel sind derselbe Ordner, oder einer liegt im anderen. Um darin Duplikate zu finden, wähle oben „Einen Ordner durchsuchen“.
search-start = Suche starten
search-changes-nothing = Die Suche selbst verändert nichts.
cancel = Abbrechen

search-title = { $source } und { $target }
search-listing = Dateien werden gesucht …
search-listed = { $name }: { $count ->
    [one] 1 Datei gefunden
   *[other] { $count } Dateien gefunden
}
search-comparing = Inhalte werden verglichen …
search-compared = { $done } von { $total } gelesen
search-cancel = Suche abbrechen
search-again = Erneut suchen
search-failed = Die Suche konnte nicht starten: { $details }
search-synced-unknown = Unikat kann nicht feststellen, welche Ordner auf diesem Rechner mit OneDrive synchronisiert sind. Eine Datei könnte dann ihre eigene Kopie sein. Deshalb startet die Suche nicht. ({ $details })
search-replace-title = Neue Suche starten?
search-replace-text = Was du beim letzten Ergebnis entschieden hast, geht dabei verloren. Deine Dateien betrifft das nicht.

found-no-search = Starte zuerst unter „Einrichten“ eine Suche.
found-redundant = doppelt belegt
found-show = Anzeigen
found-all = Alle Duplikate
found-open = Zu entscheiden
found-unchecked = Nicht geprüft
found-folders = Ordner mit Duplikaten
found-folder-filter = Ordner filtern
found-no-folders = Keine Ordner
found-top = Oberster Ordner
found-duplicates-count = { $count } doppelt, { $size }
found-same-only = Nichts zu löschen
found-open-count = { $count } zu entscheiden
found-file = Datei
found-folder = Ordner
found-reason = Grund
found-copies = Kopien
found-keeps = Bleibt
found-trash = Papierkorb
found-deletes = Wird gelöscht
found-ask = Behalten?
found-shared = Von anderen freigegeben
found-keep-all = Alle behalten
found-keep-also = Auch behalten
found-reset = Zurücksetzen
found-not-here = Hier nicht vorhanden
found-decided = Von dir entschieden
found-no-rule = Dafür gibt es keine Regel, also entscheidest du.
found-same-file = Das ist ein und dieselbe Datei. Unikat löscht hier nichts.
found-unconfirmed = Noch nicht Byte für Byte verglichen. Bis dahin löscht Unikat hier nichts.
found-rule-source = Regel: In der Quelle löschen. Abweichungen gelten nur für die einzelne Datei.
found-rule-target = Regel: Im Ziel löschen. Abweichungen gelten nur für die einzelne Datei.
found-rule-oldest = Regel: Die älteste Datei bleibt. Abweichungen gelten nur für die einzelne Datei.
found-rule-newest = Regel: Die neueste Datei bleibt. Abweichungen gelten nur für die einzelne Datei.
found-rule-folder = Regel: Die Datei in „{ $folder }“ bleibt. Abweichungen gelten nur für die einzelne Datei.
found-rule-ask = Regel: Du entscheidest bei jedem Treffer.
found-hint = Ein Klick auf eine Kopie behält sie, die anderen werden gelöscht. Bisher ist nichts gelöscht.
found-dry-run = Probelauf ansehen
found-judge = Einzeln beurteilen
found-none = Unikat hat keine Duplikate gefunden.
found-none-open = Es ist nichts zu entscheiden.
found-unchecked-text = Diese Dateien und Ordner konnte Unikat nicht vergleichen. Sie bleiben unverändert liegen.
found-unchecked-none = Unikat hat alles geprüft.
found-synced = Ein Ort ist mit dem anderen synchronisiert oder könnte es sein. Was an einem gelöscht wird, verschwindet auch am anderen. Deshalb löscht Unikat in diesem Suchlauf nichts.
found-incomplete = { $name } wurde nicht vollständig durchsucht, es können also Duplikate fehlen: { $details }
found-unknown-exclusions = Diese ausgeschlossenen Ordner gibt es hier nicht: { $details }. Sind sie richtig geschrieben?
found-download = { $count ->
    [one] Für den Vergleich Byte für Byte lädt Unikat 1 Datei mit { $size } herunter. Sie wird nicht gespeichert.
   *[other] Für den Vergleich Byte für Byte lädt Unikat { $count } Dateien mit { $size } herunter. Sie werden nicht gespeichert.
}
found-download-start = Herunterladen und vergleichen
found-download-stop = Vergleich abbrechen
found-download-failed = Der Vergleich Byte für Byte hat nicht geklappt: { $details }
found-locked = Dieses Ergebnis wurde schon ausgeführt und lässt sich nicht mehr ändern. Starte für den aktuellen Stand eine neue Suche.

folders-searching = Die Suche läuft noch. Danach siehst du hier, was welchem Ordner fehlt.
folders-one-place = Dafür braucht es zwei Orte. Wähle unter „Einrichten“ eine Quelle und ein Ziel.
folders-none = An beiden Orten gibt es keine Dateien, die das Regelwerk einbezieht.
folders-none-shown = Hier gibt es keine Ordner.
folders-same-place = Die beiden Orte überschneiden sich oder werden miteinander synchronisiert. Deshalb kopiert und verschiebt Unikat hier nichts.
folders-incomplete = { $name } wurde nicht vollständig durchsucht. Was dort nicht gefunden wurde, zählt deshalb nicht als fehlend: { $details }
folders-all = Alle Ordner { $count }
folders-different = Unterschiedlich { $count }
folders-alone = Ohne Gegenstück { $count }
folders-list = Ordner
folders-files = Dateien
folders-result = Ergebnis
folders-count = { $count ->
    [one] 1 Datei
   *[other] { $count } Dateien
}
folders-same = Gleich
folders-source-more = Quelle hat { $count } mehr
folders-target-more = Ziel hat { $count } mehr
folders-other-files = Unterschiedliche Dateien
folders-not-sure = Nicht alles geprüft
folders-no-counterpart = Kein Gegenstück gefunden
folders-new-folder = Kein Gegenstück gefunden. Was du kopierst oder verschiebst, kommt hier in den Ordner „{ $folder }“.
folders-common = { $count } davon auf beiden Seiten
folders-find-target = Im Ziel suchen …
folders-find-source = In der Quelle suchen …
folders-missing-target = { $count ->
    [one] Eine Datei fehlt im Ziel
   *[other] { $count } Dateien fehlen im Ziel
}
folders-missing-source = { $count ->
    [one] Eine Datei fehlt in der Quelle
   *[other] { $count } Dateien fehlen in der Quelle
}
folders-elsewhere-target = { $count ->
    [one] Eine Datei liegt im Ziel in einem anderen Ordner
   *[other] { $count } Dateien liegen im Ziel in einem anderen Ordner
}
folders-elsewhere-source = { $count ->
    [one] Eine Datei liegt in der Quelle in einem anderen Ordner
   *[other] { $count } Dateien liegen in der Quelle in einem anderen Ordner
}
folders-unclear-target = { $count ->
    [one] Eine Datei ist im Ziel vielleicht unter dem, was Unikat nicht prüfen konnte
   *[other] { $count } Dateien sind im Ziel vielleicht unter dem, was Unikat nicht prüfen konnte
}
folders-unclear-source = { $count ->
    [one] Eine Datei ist in der Quelle vielleicht unter dem, was Unikat nicht prüfen konnte
   *[other] { $count } Dateien sind in der Quelle vielleicht unter dem, was Unikat nicht prüfen konnte
}
folders-unchecked = { $count ->
    [one] Etwas in diesem Ordner konnte Unikat nicht prüfen. Den Grund siehst du unter „Duplikate“.
   *[other] { $count } Dateien oder Ordner hier konnte Unikat nicht prüfen. Die Gründe siehst du unter „Duplikate“.
}
folders-nothing-missing = Von hier fehlt am anderen Ort nichts.
folders-select-all = Alle auswählen
folders-copy = Kopieren
folders-move = Verschieben
folders-copies-marked = { $count ->
    [one] 1 Kopie vorgemerkt
   *[other] { $count } Kopien vorgemerkt
}
folders-moves-marked = { $count ->
    [one] 1 Datei zum Verschieben vorgemerkt
   *[other] { $count } Dateien zum Verschieben vorgemerkt
}
folders-will-copy = wird kopiert
folders-will-move = wird verschoben
folders-will-go = wird als Duplikat gelöscht
folders-hint = Vorhandene Dateien werden nie überschrieben. Bisher ist nichts übertragen.
folders-find-title-target = Ordner im Ziel suchen
folders-find-title-source = Ordner in der Quelle suchen
folders-find-text = Unikat sucht „{ $name }“ nach den Inhalten der { $count ->
    [one] einen Datei
   *[other] { $count } Dateien
} darin, nicht nur nach dem Namen.
folders-find-none = Dort liegt keine dieser Dateien, und kein Ordner heißt so.
folders-find-common = { $common } von { $count } Dateien gemeinsam
folders-find-name-only = Nur der Name ist gleich, keine gemeinsamen Dateien
folders-find-more = { $count ->
    [one] Ein weiterer Ordner hat weniger gemeinsam.
   *[other] { $count } weitere Ordner haben weniger gemeinsam.
}
folders-find-choose = Diesen Ordner abgleichen

judge-title = Welches bleibt? Bild { $number } von { $total }
judge-title-file = Welche bleibt? Datei { $number } von { $total }
judge-keep-left = Links behalten
judge-keep-right = Rechts behalten
judge-keep-both = Beide behalten
judge-keep-all = Alle { $count } behalten
judge-skip = Überspringen
judge-undo = Zurück
judge-undo-last = Letztes Urteil zurücknehmen
judge-details = { $name }, { $size }, geändert am { $date }
judge-hint-two = Beide Dateien sind identisch. Du wählst, welche davon bleibt.
judge-hint-first = Von dieser Datei gibt es { $count } Kopien. Deine Wahl tritt danach gegen die nächste an.
judge-hint-next = Von dieser Datei gibt es { $count } Kopien. Links steht deine Wahl, rechts die nächste Kopie.
judge-hint-last = Von dieser Datei gibt es { $count } Kopien. Links steht deine Wahl, rechts die letzte Kopie.
judge-strip = Verlauf
judge-word-now = jetzt
judge-word-one = gewählt
judge-word-all = alle
judge-word-open = offen
judge-done = Fertig
judge-done-title = { $count ->
    [one] Eine Datei durchgesehen
   *[other] Alle { $count } Dateien durchgesehen
}
judge-sum-source = { $count ->
    [one] 1 bleibt in der Quelle
   *[other] { $count } bleiben in der Quelle
}
judge-sum-target = { $count ->
    [one] 1 bleibt im Ziel
   *[other] { $count } bleiben im Ziel
}
judge-sum-one = { $count ->
    [one] Von 1 bleibt eine Kopie
   *[other] Von { $count } bleibt je eine Kopie
}
judge-sum-all = { $count ->
    [one] 1 bleibt mit allen Kopien
   *[other] { $count } bleiben mit allen Kopien
}
judge-sum-open = { $count ->
    [one] 1 ist noch offen
   *[other] { $count } sind noch offen
}
judge-nothing-deleted = Gelöscht wird erst, wenn du nach dem Probelauf zustimmst.
judge-next-folder = Weiter mit „{ $folder }“

preview-loading = Bild wird geladen …
preview-none = Dieses Format kann Unikat nicht anzeigen.
preview-changed = Diese Datei wurde seit der Suche geändert oder gelöscht.
preview-failed = Das Bild lässt sich nicht laden: { $details }
preview-retry = Erneut versuchen

reason-placeholder = Liegt nur in der Cloud und nicht auf diesem Rechner
reason-no-checksum = OneDrive liefert keine Prüfsumme
reason-name = Der Name enthält Zeichen, mit denen Unikat nicht sicher arbeiten kann
reason-shared = Von anderen freigegeben, das Regelwerk bezieht das nicht ein
reason-changed = Hat sich während der Suche geändert
reason-link = Verknüpfung, der Unikat nicht folgt
reason-excluded = Vom Regelwerk ausgeschlossen
reason-photo-library = Mediathek der App „Fotos“. Löschen darin könnte sie beschädigen.
reason-unreadable = Lässt sich nicht lesen: { $details }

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

plan-banner = Das ist ein Probelauf. Noch wurde keine Datei verändert. So würde es ablaufen:
plan-trash = in den Papierkorb
plan-forever = endgültig löschen
plan-copy = kopieren
plan-move = verschieben
plan-untouched = nicht angefasst
plan-open = { $count } noch zu entscheiden
plan-filters = Anzeigen
plan-show-all = Alles { $count }
plan-show-deleted = Löschen { $count }
plan-show-transferred = Kopieren und verschieben { $count }
plan-show-untouched = Nicht angefasst { $count }
plan-nothing = Es gibt nichts zu tun: Die Suche hat keine Duplikate gefunden, und zum Kopieren oder Verschieben ist nichts vorgemerkt.
plan-list = Dateien
plan-column-what = Aktion
plan-column-file = Datei
plan-column-place = Ort
plan-column-stays = Es bleibt
plan-column-why = Grund
plan-column-bytes = Größe in Byte
plan-more-copies = { $count ->
    [one] und eine weitere
   *[other] und { $count } weitere
}
plan-what-trash = Papierkorb
plan-what-forever = Endgültig löschen
plan-what-copy = Kopieren
plan-what-move = Verschieben
plan-what-untouched = Nicht angefasst
plan-stays-unchanged = unverändert
plan-stays-all = alle { $count } Kopien
plan-why-open = Noch zu entscheiden
plan-why-same-file = Ist dieselbe Datei, keine Kopie
plan-why-unconfirmed = Noch nicht Byte für Byte verglichen
plan-why-missing-target = Fehlt im Ziel
plan-why-missing-source = Fehlt in der Quelle
plan-why-renamed = Neuer Name: { $name }
plan-why-move-forever = Das Original wird endgültig gelöscht
plan-by-rule = Regel
plan-by-user = Deine Entscheidung
plan-save = Liste speichern …
plan-file-name = Unikat Probelauf
plan-run = Ausführen …

run-trash-title = { $count ->
    [one] Eine Datei in den Papierkorb legen?
   *[other] { $count } Dateien in den Papierkorb legen?
}
run-trash-agree = In den Papierkorb legen
run-title = Den Plan ausführen?
run-agree = Ausführen
run-copy-text = { $count ->
    [one] „{ $name }“ bekommt eine Kopie ({ $size }).
   *[other] „{ $name }“ bekommt { $count } Kopien ({ $size }).
}
run-move-text = { $count ->
    [one] Nach „{ $name }“ wird eine Datei verschoben ({ $size }). Das Original geht erst, wenn die Kopie geprüft ist.
   *[other] Nach „{ $name }“ werden { $count } Dateien verschoben ({ $size }). Jedes Original geht erst, wenn seine Kopie geprüft ist.
}
run-transfer-checks = Dabei wird keine Datei überschrieben. Ist ein Name inzwischen vergeben, bekommt die Kopie eine Nummer.
run-trash-text = { $count ->
    [one] „{ $name }“: Eine Datei ({ $size }) kommt in den Papierkorb.
   *[other] „{ $name }“: { $count } Dateien ({ $size }) kommen in den Papierkorb.
}
run-trash-local = Zurückholen kannst du sie über den Papierkorb dieses Rechners.
run-trash-personal = Zurückholen kannst du sie 30 Tage lang im Browser, im Papierkorb von OneDrive.
run-trash-business = Zurückholen kannst du sie 93 Tage lang im Browser, im Papierkorb von OneDrive, wenn euer Administrator nichts anderes eingestellt hat.
run-forever-title = Hier gibt es keinen Papierkorb
run-forever-text = { $count ->
    [one] „{ $name }“: Hier kann Unikat nur endgültig löschen. Eine Datei ({ $size }) wäre sofort weg und ließe sich nicht zurückholen.
   *[other] „{ $name }“: Hier kann Unikat nur endgültig löschen. { $count } Dateien ({ $size }) wären sofort weg und ließen sich nicht zurückholen.
}
run-refused-title = Der Papierkorb nimmt nicht alles
run-refused-text = { $count ->
    [one] „{ $name }“: Eine Datei ({ $size }) hat der Papierkorb nicht angenommen, weil sie zu groß ist oder es dort keinen gibt. Sie liegt noch da. Löschst du sie endgültig, ist sie sofort weg und lässt sich nicht zurückholen.
   *[other] „{ $name }“: { $count } Dateien ({ $size }) hat der Papierkorb nicht angenommen, weil sie zu groß sind oder es dort keinen gibt. Sie liegen noch da. Löschst du sie endgültig, sind sie sofort weg und lassen sich nicht zurückholen.
}
run-forever-copies = Von jeder dieser Dateien bleibt eine identische Kopie.
run-forever-agree = { $count ->
    [one] Eine Datei endgültig löschen
   *[other] { $count } Dateien endgültig löschen
}
run-forever-agree-all = { $count ->
    [one] Ausführen und eine Datei endgültig löschen
   *[other] Ausführen und { $count } Dateien endgültig löschen
}
run-forever-ask = { $count ->
    [one] Eine Datei endgültig löschen …
   *[other] { $count } Dateien endgültig löschen …
}
run-shared-text = { $count ->
    [one] Eine Datei gehört anderen, die sie mit dir geteilt haben. Sie verschwindet auch für die anderen.
   *[other] { $count } Dateien gehören anderen, die sie mit dir geteilt haben. Sie verschwinden auch für die anderen.
}
run-checks = Vor jedem Löschen prüft Unikat noch einmal, ob die Datei und eine Kopie, die bleibt, da und unverändert sind.
run-preparing = Unikat bereitet alles vor …
run-working = Unikat arbeitet
run-stopping = Unikat hält an
run-progress = { $done } von { $total } Dateien
run-left-so-far = { $count ->
    [one] Bei einer Datei hat es nicht geklappt. Den Grund siehst du am Ende.
   *[other] Bei { $count } Dateien hat es nicht geklappt. Die Gründe siehst du am Ende.
}
run-keep-open = Lass Unikat so lange geöffnet. Alles, was geschieht, steht im Protokoll.
run-stop = Anhalten
run-go-on = { $count ->
    [one] Mit einer Datei fortsetzen
   *[other] Mit { $count } Dateien fortsetzen
}
run-back = Zurück zum Probelauf
run-not-started = Es wurde nichts verändert
run-synced = Die beiden Orte werden inzwischen miteinander synchronisiert. Was an einem gelöscht wird, verschwindet auch am anderen. Deshalb ändert Unikat hier nichts.
run-log-failed = Das Protokoll lässt sich nicht schreiben oder lesen. Ohne Protokoll ändert Unikat nichts. ({ $details })
run-place-failed = Ein Ort ist nicht erreichbar. Ist das Laufwerk verbunden? ({ $details })
run-full = Für „{ $file }“ reicht der Platz nicht. Schaffe Platz am anderen Ort oder, wenn Unikat aus OneDrive kopiert, auf diesem Rechner. Dann kannst du fortsetzen.
run-busy = Unikat arbeitet gerade noch an deinen Dateien. Danach kannst du neu suchen.
run-update-waits = Das Update wartet, bis Unikat mit deinen Dateien fertig ist.
run-update-first = Unikat installiert gerade ein Update und startet danach neu. Führe den Plan erst dann aus.
run-quit-title = Unikat arbeitet gerade
run-quit-text = Unikat hält an, sobald keine Datei mehr halb fertig ist, und beendet sich dann. Den Rest kannst du später unter „Protokolle“ fortsetzen.
run-quit-agree = Anhalten und beenden

logs-title = Protokolle
logs-purpose = Hier steht zu jedem Lauf, was gelöscht, kopiert und verschoben wurde, was nicht und warum.
logs-none = Noch kein Protokoll. Es entsteht, sobald Unikat Dateien löscht, kopiert oder verschiebt.
logs-interrupted = Unikat wurde bei der Arbeit an deinen Dateien unterbrochen. Unter „Protokolle“ siehst du, was erledigt ist, und kannst den Rest fortsetzen.
log-reading = Wird gelesen …
log-back = Alle Protokolle
log-unreadable = „{ $file }“ lässt sich nicht lesen: { $details }
log-interrupted = unterbrochen
log-count-deleted = { $count } gelöscht
log-count-copied = { $count } kopiert
log-count-moved = { $count } verschoben
log-count-left = { $count } nicht erledigt
log-count-open = { $count } offen
log-result-done = Erledigt
log-result-but = { $count ->
    [one] Erledigt, bis auf eine Datei
   *[other] Erledigt, bis auf { $count } Dateien
}
log-result-open = { $count ->
    [one] Angehalten, eine Datei ist noch offen
   *[other] Angehalten, { $count } Dateien sind noch offen
}
log-result-interrupted = Unterbrochen
log-times = { $name }, { $started } bis { $ended }
log-started = { $name }, begonnen { $started }
log-ended-early = Der Lauf endete vorzeitig: { $details }
log-trashed-total = im Papierkorb
log-deleted-total = endgültig gelöscht
log-copied-total = kopiert
log-moved-total = verschoben
log-stayed-total = kopiert, Original noch da
log-left-total = nicht erledigt
log-open-total = noch offen
log-show-left = Nicht erledigt { $count }
log-column-what = Ergebnis
log-open = Offen
log-unclear = Unklar
log-unclear-why = Hier wurde Unikat unterbrochen. Beim Fortsetzen prüft es die Datei.
log-trashed = Im Papierkorb
log-deleted = Endgültig gelöscht
log-presumed-why = Vermutlich kurz vor der Unterbrechung gelöscht
log-copied = Kopiert
log-moved = Verschoben
log-stayed = Nur kopiert
log-not-copied = Nicht kopiert
log-not-moved = Nicht verschoben
log-original-trashed = Das Original liegt im Papierkorb
log-original-deleted = Das Original ist endgültig gelöscht
log-left = Nicht gelöscht
log-why-changed = Seit der Suche geändert
log-why-gone = War schon nicht mehr da
log-why-no-copy = Keine unveränderte Kopie mehr da
log-why-same-file = Ist dieselbe Datei wie die Kopie
log-why-no-trash = Der Papierkorb nimmt sie nicht
log-why-not-whole = OneDrive gibt die Datei nicht vollständig heraus. Bei Live Photos fehlt dann das Video, deshalb bleibt das Original.
log-why-altered = OneDrive hat die Kopie „{ $name }“ beim Speichern verändert. Sie liegt dort, das Original bleibt.
log-why-failed = Fehler: { $details }
log-save = Protokoll speichern …
log-file-name = Unikat Protokoll
log-save-failed = Die Datei ließ sich nicht speichern: { $details }
