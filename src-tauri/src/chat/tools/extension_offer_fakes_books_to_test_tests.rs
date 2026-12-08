//! The other fifteen invented extensions of the offer tests, from "Bücher" to "Test-Erweiterung".

use super::Fake;

pub(super) const BOOKS_TO_TEST: [Fake; 15] = [
    (
        "Bücher",
        &[
            (
                "reading_list",
                "Leseliste",
                "Lists books to read",
                "Welche Bücher stehen auf meiner Leseliste?",
            ),
            (
                "add_book",
                "Buch hinzufügen",
                "Adds a book to the reading list",
                "Setz Der Name des Windes auf meine Leseliste",
            ),
        ],
    ),
    (
        "Filme",
        &[
            (
                "watchlist",
                "Merkliste",
                "Movies on the watchlist",
                "Welche Filme wollte ich noch sehen?",
            ),
            (
                "rate_movie",
                "Film bewerten",
                "Rates a movie",
                "Gib dem Film Dune fünf Sterne",
            ),
        ],
    ),
    (
        "Paketverfolgung",
        &[
            (
                "track_parcel",
                "Paket verfolgen",
                "Shows where a parcel is",
                "Wo ist mein Paket von Zalando?",
            ),
            (
                "parcels",
                "Pakete",
                "Lists expected parcels",
                "Welche Pakete kommen diese Woche?",
            ),
        ],
    ),
    (
        "Passwörter",
        &[
            (
                "weak_passwords",
                "Schwache Passwörter",
                "Finds weak passwords",
                "Welche meiner Passwörter sind unsicher?",
            ),
            (
                "password_age",
                "Alter der Passwörter",
                "Passwords older than a year",
                "Welche Passwörter habe ich lange nicht geändert?",
            ),
        ],
    ),
    (
        "Smart Home",
        &[
            (
                "light_on",
                "Licht einschalten",
                "Switches a light on",
                "Mach das Licht im Wohnzimmer an",
            ),
            (
                "thermostat",
                "Heizung einstellen",
                "Sets the heating",
                "Stell die Heizung im Bad auf 22 Grad",
            ),
            (
                "door_status",
                "Türstatus",
                "Whether doors are locked",
                "Ist die Haustür abgeschlossen?",
            ),
        ],
    ),
    (
        "Nachrichten",
        &[
            (
                "headlines",
                "Schlagzeilen",
                "Today's headlines",
                "Was sind die Schlagzeilen heute?",
            ),
            (
                "topic_news",
                "Nachrichten zu einem Thema",
                "News about a topic",
                "Gibt es Neuigkeiten zur Bundestagswahl?",
            ),
        ],
    ),
    (
        "Zeiterfassung",
        &[
            (
                "start_timer",
                "Zeit starten",
                "Starts tracking time for a project",
                "Starte die Zeiterfassung für Projekt HaexVault",
            ),
            (
                "hours_week",
                "Stunden der Woche",
                "Hours tracked this week",
                "Wie viele Stunden habe ich diese Woche gearbeitet?",
            ),
        ],
    ),
    (
        "Vokabeln",
        &[
            (
                "practice",
                "Vokabeln üben",
                "Starts a vocabulary practice",
                "Lass uns Spanisch Vokabeln üben",
            ),
            (
                "add_word",
                "Vokabel hinzufügen",
                "Adds a word to learn",
                "Füge das Wort perro mit Bedeutung Hund hinzu",
            ),
        ],
    ),
    (
        "Medikamente",
        &[
            (
                "next_dose",
                "Nächste Einnahme",
                "When the next dose is due",
                "Wann muss ich die nächste Tablette nehmen?",
            ),
            (
                "add_medication",
                "Medikament eintragen",
                "Adds a medication schedule",
                "Trag Ibuprofen dreimal täglich ein",
            ),
        ],
    ),
    (
        "Geburtstage",
        &[
            (
                "upcoming_birthdays",
                "Nächste Geburtstage",
                "Upcoming birthdays",
                "Wer hat als Nächstes Geburtstag?",
            ),
            (
                "gift_ideas",
                "Geschenkideen",
                "Gift ideas noted for a person",
                "Was wollte ich Mama zum Geburtstag schenken?",
            ),
        ],
    ),
    (
        "Auto",
        &[
            (
                "fuel_log",
                "Tankbuch",
                "Logs a refuel",
                "Ich habe für 60 Euro getankt",
            ),
            (
                "service_due",
                "Nächste Inspektion",
                "When the car service is due",
                "Wann muss das Auto zur Inspektion?",
            ),
        ],
    ),
    (
        "Abos",
        &[
            (
                "subscriptions",
                "Abos anzeigen",
                "Lists paid subscriptions",
                "Welche Abos bezahle ich gerade?",
            ),
            (
                "cancel_hint",
                "Kündigungsfrist",
                "Notice period of a subscription",
                "Bis wann kann ich Netflix kündigen?",
            ),
        ],
    ),
    (
        "Dokumente",
        &[
            (
                "find_document",
                "Dokument finden",
                "Finds scanned documents",
                "Wo ist mein Mietvertrag?",
            ),
            (
                "expiring_documents",
                "Ablaufende Dokumente",
                "Documents that expire soon",
                "Wann läuft mein Reisepass ab?",
            ),
        ],
    ),
    (
        "Spiele",
        &[
            (
                "play_time",
                "Spielzeit",
                "Time played this week",
                "Wie lange habe ich diese Woche gespielt?",
            ),
            (
                "game_backlog",
                "Spieleliste",
                "Games still to play",
                "Welche Spiele wollte ich noch spielen?",
            ),
        ],
    ),
    (
        "Test-Erweiterung",
        &[
            (
                "count_entries",
                "Einträge zählen",
                "Counts the entries",
                "Wie viele Einträge habe ich?",
            ),
            (
                "add_entry",
                "Eintrag hinzufügen",
                "Adds an entry",
                "Füge einen Eintrag Milch hinzu",
            ),
            (
                "slow_echo",
                "Langsames Echo",
                "Echoes text slowly",
                "Gib ein langsames Echo von hallo",
            ),
        ],
    ),
];
