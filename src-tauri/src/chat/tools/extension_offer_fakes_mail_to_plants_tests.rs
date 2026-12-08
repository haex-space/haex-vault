//! The first fifteen invented extensions of the offer tests, from "Haex Mail" to "Pflanzen".

use super::Fake;

pub(super) const MAIL_TO_PLANTS: [Fake; 15] = [
    (
        "Haex Mail",
        &[
            (
                "count_unread",
                "Ungelesene Mails zählen",
                "Counts the unread mails in the inbox",
                "Wie viele ungelesene Mails habe ich?",
            ),
            (
                "search_mail",
                "Mails suchen",
                "Searches mails by sender or subject",
                "Suche die Mail von Anna über die Rechnung",
            ),
            (
                "archive_mail",
                "Mail archivieren",
                "Moves a mail to the archive",
                "Archiviere die letzte Mail von Tom",
            ),
        ],
    ),
    (
        "Kalender",
        &[
            (
                "list_events",
                "Termine anzeigen",
                "Lists the events of a day",
                "Welche Termine habe ich morgen?",
            ),
            (
                "add_event",
                "Termin eintragen",
                "Adds an event to the calendar",
                "Trag einen Termin beim Zahnarzt am Freitag ein",
            ),
        ],
    ),
    (
        "Notizen",
        &[
            (
                "add_note",
                "Notiz anlegen",
                "Creates a note",
                "Notiere dir, dass ich Brot kaufen muss",
            ),
            (
                "find_note",
                "Notiz finden",
                "Finds notes by text",
                "Finde meine Notiz zum Urlaub",
            ),
        ],
    ),
    (
        "Wetter",
        &[
            (
                "forecast",
                "Wettervorhersage",
                "Weather forecast for a place",
                "Wird es morgen in Berlin regnen?",
            ),
            (
                "current_weather",
                "Aktuelles Wetter",
                "Current weather at a place",
                "Wie warm ist es gerade draußen?",
            ),
        ],
    ),
    (
        "Aufgaben",
        &[
            (
                "add_task",
                "Aufgabe hinzufügen",
                "Adds a task to a list",
                "Setz Rasen mähen auf meine Aufgabenliste",
            ),
            (
                "open_tasks",
                "Offene Aufgaben",
                "Lists open tasks",
                "Was steht auf meiner Aufgabenliste?",
            ),
            (
                "complete_task",
                "Aufgabe erledigen",
                "Marks a task as done",
                "Hake die Aufgabe Steuererklärung ab",
            ),
        ],
    ),
    (
        "Kontakte",
        &[
            (
                "find_contact",
                "Kontakt finden",
                "Finds a contact by name",
                "Wie ist die Telefonnummer von Paul?",
            ),
            (
                "add_contact",
                "Kontakt anlegen",
                "Adds a contact",
                "Speichere Lisa mit der Nummer 0176 als Kontakt",
            ),
        ],
    ),
    (
        "Fotos",
        &[
            (
                "search_photos",
                "Fotos suchen",
                "Searches photos by place or date",
                "Zeig mir die Fotos vom Strand",
            ),
            (
                "count_photos",
                "Fotos zählen",
                "Counts photos in an album",
                "Wie viele Fotos sind im Album Hochzeit?",
            ),
        ],
    ),
    (
        "Musik",
        &[
            (
                "play_song",
                "Lied abspielen",
                "Plays a song",
                "Spiel das Lied Bohemian Rhapsody",
            ),
            (
                "pause_music",
                "Musik pausieren",
                "Pauses the music",
                "Halt die Musik an",
            ),
            (
                "next_song",
                "Nächstes Lied",
                "Skips to the next song",
                "Spring zum nächsten Lied",
            ),
        ],
    ),
    (
        "Rezepte",
        &[
            (
                "find_recipe",
                "Rezept finden",
                "Finds recipes by ingredient",
                "Was kann ich mit Zucchini kochen?",
            ),
            (
                "shopping_list",
                "Einkaufsliste",
                "Ingredients of a recipe as a shopping list",
                "Was muss ich für Lasagne einkaufen?",
            ),
        ],
    ),
    (
        "Finanzen",
        &[
            (
                "account_balance",
                "Kontostand",
                "Balance of a bank account",
                "Wie hoch ist mein Kontostand?",
            ),
            (
                "monthly_spending",
                "Ausgaben des Monats",
                "Spending of the current month by category",
                "Wie viel Geld habe ich diesen Monat für Essen ausgegeben?",
            ),
        ],
    ),
    (
        "Fitness",
        &[
            (
                "steps_today",
                "Schritte heute",
                "Steps walked today",
                "Wie viele Schritte bin ich heute gegangen?",
            ),
            (
                "log_workout",
                "Training eintragen",
                "Logs a workout",
                "Trag 30 Minuten Joggen als Training ein",
            ),
        ],
    ),
    (
        "Lesezeichen",
        &[
            (
                "add_bookmark",
                "Lesezeichen setzen",
                "Saves a web page as bookmark",
                "Speichere diese Seite als Lesezeichen",
            ),
            (
                "find_bookmark",
                "Lesezeichen finden",
                "Finds bookmarks",
                "Finde mein Lesezeichen zu Rust",
            ),
        ],
    ),
    (
        "Reisen",
        &[
            (
                "find_train",
                "Zugverbindung",
                "Finds train connections",
                "Wann fährt der nächste Zug nach Hamburg?",
            ),
            (
                "trip_plan",
                "Reiseplan",
                "Shows the plan of a trip",
                "Was steht für meine Reise nach Rom an?",
            ),
        ],
    ),
    (
        "Haushalt",
        &[
            (
                "cleaning_plan",
                "Putzplan",
                "Shows who cleans what this week",
                "Wer ist diese Woche mit Bad putzen dran?",
            ),
            (
                "add_chore",
                "Hausarbeit eintragen",
                "Adds a chore to the plan",
                "Trag Fenster putzen für Samstag ein",
            ),
        ],
    ),
    (
        "Pflanzen",
        &[
            (
                "water_plants",
                "Pflanzen gießen",
                "Which plants need water today",
                "Welche Pflanzen muss ich heute gießen?",
            ),
            (
                "add_plant",
                "Pflanze hinzufügen",
                "Adds a plant",
                "Füge meine neue Monstera hinzu",
            ),
        ],
    ),
];
