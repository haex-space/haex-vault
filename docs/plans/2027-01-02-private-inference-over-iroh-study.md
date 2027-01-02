# Machbarkeitsstudie: OpenAI-kompatible Inference über Vault und iroh

**Stand:** 2027-01-02  
**Ziel:** Einen OpenAI-kompatiblen Inference-Server auf einer GPU-Maschine für ausgewählte andere HaexVaults erreichbar machen, sodass er in HaexVault wie ein normaler Modellanbieter genutzt wird.

## Ergebnis in einem Satz

**Machbar mit guter Wiederverwendung des bestehenden Modell- und Peer-Stacks.** Für HaexVault-zu-HaexVault-Nutzung sollte iroh einen eigenen, eng begrenzten Inference-Datenkanal tragen. Ein generisches IP-VPN oder ein allgemeiner TCP-Tunnel ist dafür nicht nötig. Für eine belastbare erste Version schätze ich nach einem kurzen technischen Spike **20–30 Personentage**; der Spike selbst braucht **3–5 Personentage**.

## Was im Repo bereits vorhanden ist

- HaexVault kann beliebig viele OpenAI-kompatible Server als Provider speichern. Die Adresse und ein optionaler API-Schlüssel werden verwaltet; Modelle werden abgefragt und erscheinen im bestehenden Modellkatalog. Siehe Spec 055 und Spec 128.
- Der bestehende Adapter unterstützt `/models`, `/chat/completions`, Streaming und Tool-Aufrufe. Er sendet HTTP-Anfragen per `reqwest` an eine gewöhnliche Basis-URL.
- Das Modell-System hat einen `ProviderAdapter`-Vertrag. Chat, Modellwahl und die nachgelagerten Funktionen hängen damit nicht direkt an HTTP oder einem bestimmten Inference-Server.
- iroh läuft bereits im Vault-Prozess. Zusätzliche Protokolle können am existierenden Endpoint registriert werden. Spec 056 nutzt diesen Weg für `haex-files/1`.
- Vault-Geräte authentisieren sich über signierte Gerätelisten. Für fremde Vaults gibt es bereits `sync::foreign_auth`: Ein Gerät kann als Kontakt authentifiziert werden. Spec 056 ergänzt darauf aufbauend explizite Dateifreigaben.
- Für entfernte Modellziele gibt es bereits eine Einordnung des Datenziels und eine Einwilligungslogik. Ein Modell auf einer anderen Maschine ist kein rein lokales Modell und muss als Netzwerkziel angezeigt werden.

## Empfohlener Schnitt

### Zielbild

Der Betreiber startet auf der GPU-Maschine einen üblichen Inference-Server, zum Beispiel llama.cpp, vLLM oder Ollama mit OpenAI-kompatibler API. HaexVault auf derselben Maschine bindet ihn als lokalen Backend-Dienst ein und bietet einen ausgewählten Modellzugang für freigegebene Vaults an. Ein berechtigtes anderes HaexVault fügt diesen Zugang als Modellanbieter hinzu und verwendet seine Modelle im normalen Chat und in anderen Modellfunktionen.

### Verbindung

1. Der Host-Betreiber trägt den lokalen Server (zum Beispiel `http://127.0.0.1:8000/v1`) in HaexVault ein.
2. Der Betreiber gibt den Modellzugang ausgewählten Kontakten/Vaults frei. Die Freigabe benennt Modelle und Zugriffsrechte; Widerruf stoppt neue und laufende Anfragen.
3. Das nutzende Vault verbindet sich über die bestehende Vault-/Kontaktidentität und iroh mit dem Inference-Protokoll des Hosts.
4. HaexVault fragt die Modellliste ab und streamt Chat-Anfragen samt Antwort über diesen Kanal. Der lokale Inference-Server bleibt an `localhost` gebunden und muss nicht öffentlich erreichbar sein.
5. HaexVault zeigt vor dem ersten Versand klar an, dass Eingaben und gegebenenfalls Bilder an die ausgewählte GPU-Maschine gehen.

Die UX soll wie ein normaler OpenAI-kompatibler Provider aussehen. Der Transport kann intern iroh sein; die Nutzer müssen keine IP-Adresse, Portweiterleitung oder öffentliche API-Adresse verwalten. In diesem Vorschlag bedeutet „normal nutzbar“: aus HaexVault heraus, auch in Modellfunktionen, die den vorhandenen Provider-Vertrag nutzen. Ein beliebiger OpenAI-SDK-Client außerhalb von HaexVault kann einen privaten iroh-Endpunkt nicht direkt ansprechen; dafür bräuchte es einen separaten HTTPS-Gateway.

### Verfügbarkeit im MVP

Der bestehende iroh-Endpoint gehört zur geöffneten Vault-Sitzung. Daher muss HaexVault auf der GPU-Maschine im MVP laufen und die freigegebene Vault geöffnet bleiben. Das ist für eine dauerhaft eingeschaltete Desktop-/Server-Installation machbar, aber noch kein eigenständiger `systemd`-Dienst. Ein unbeaufsichtigter Headless-Host, der unabhängig von der Tauri-App läuft, wäre eine zusätzliche Ausbaustufe und ist nicht in den 20–30 PT enthalten; grobe Zusatzschätzung: **5–10 PT**, zu präzisieren nach einem Spike.

## Warum kein generischer TCP-Tunnel

Ein TCP-Tunnel wäre zunächst verlockend, weil der bestehende Adapter dann vermeintlich unverändert bliebe. Er würde aber einen breiten Zugriff auf einen Netzwerkdienst abbilden und hätte zusätzliche Fragen zu Zieladresse, DNS-Auflösung, SSRF, offenen Ports und Tunnel-Lebenszyklus. Für den konkreten Modellzugang kann HaexVault die benötigten Operationen selbst begrenzen: Modelle auflisten und Chat-Anfragen ausführen. Das passt besser zu bestehenden Modellberechtigungen und lässt sich gezielter freigeben, widerrufen und drosseln.

Ein generischer Tunnel kann später als separates Produktziel bewertet werden. Er ist kein notwendiger Baustein für entfernte Inference.

## Aufwandsschätzung

Schätzung für einen erfahrenen Rust-/Tauri-Entwickler, inklusive fokussierter Tests und UI-Anbindung. Unsicherheit derzeit etwa ±30 %, weil der Datenkanal und Streaming-Verhalten noch nicht gespiked wurden.

| Arbeit | Aufwand |
| --- | ---: |
| Spike: Modelle abfragen, Chat-Streaming und Abbruch über iroh messen; Relay-Fallback und große Requests prüfen | 3–5 PT |
| Freigabe, Vault-/Kontaktberechtigung, Widerruf und laufende Anfragen abbrechen | 4–6 PT |
| Inference-Protokoll und Client-Adapter für Modellliste, Chat-Streaming, Tool-Aufrufe und Fehler | 5–7 PT |
| Provider-Einrichtung, Freigabe-UI und Empfänger-UX in den vorhandenen Modell-Einstellungen | 3–5 PT |
| Datenschutz-/Einwilligungsanzeige, Verbindungsstatus, Offline- und Kapazitätsfehler | 2–3 PT |
| Integrationstests über zwei Vaults, Fehlerfälle, Sicherheitsreview und Dokumentation | 3–4 PT |
| **MVP gesamt einschließlich Spike** | **20–30 PT** |

Als Kalenderzeit entspricht das bei einer Person grob **4–6 Wochen**. Bei zwei Personen lässt sich die UI-/Providerarbeit teilweise parallelisieren, aber Protokoll und Sicherheitsmodell sind gemeinsame Voraussetzungen.

Nicht in der Schätzung enthalten: Betrieb oder Bereitstellung des GPU-Servers selbst, Modell-Downloads, GPU-Treiber, ein eigenständiger Headless-Dienst, Multi-User-Scheduling über eine einfache Warteschlange hinaus, Abrechnung, öffentliche anonyme API-Nutzung, Load-Balancing über mehrere GPU-Hosts und Support für beliebige Drittanbieter-Clients ohne HaexVault.

## Hauptrisiken und offene Produktentscheidungen

1. **Wer darf den Host nutzen?** Empfehlung: zuerst explizit freigegebene Kontakte/Vaults. „Jede Vault mit Link“ oder öffentlicher Zugriff braucht ein anderes Einladungs- und Missbrauchsmodell.
2. **Welche API-Oberfläche ist v1?** Empfehlung: vorhandenes HaexVault-Modellprotokoll abbilden – Modellliste und Chat Completions mit Streaming, Tool-Aufrufen und vorhandenen Request-Feldern. Responses API und server-spezifische Endpunkte später.
3. **Kann der Relay-Datenpfad große/anhaltende Streams tragen?** iroh kann direkte Verbindungen herstellen und auf Relays zurückfallen. Der produktive Relay-Fallback muss dennoch mit langen Generierungen, großen Prompts und Bilddaten getestet werden; aktuelle öffentliche Relay-Quoten und Betriebsbedingungen dürfen nicht als dauerhaft zugesichert vorausgesetzt werden.
4. **Ressourcenverbrauch und Fairness.** Eine GPU kann eine oder mehrere gleichzeitige Anfragen bedienen. Der Host braucht mindestens eine begrenzte Warteschlange, Abbruch, klare „beschäftigt“-Antwort und Limits pro freigegebener Vault.
5. **API-Kompatibilität ist keine Garantie für identisches Modellverhalten.** Tools, Vision, JSON-Modus und Kontextgrenzen hängen vom verwendeten Server und Modell ab. Die bestehende HaexVault-Modellfähigkeit muss diese Unterschiede weiter anzeigen.
6. **Andere Vaults sind nicht automatisch eigene Geräte.** Die heutige Cross-Vault-Authentisierung kennt Kontakte und Blockierungen; sie gewährt aber nicht automatisch Modellzugriff. Dafür ist eine neue, explizite Freigabe erforderlich.
7. **Host-Verfügbarkeit.** Im MVP hängt die Erreichbarkeit an einer offenen Vault-Sitzung. Soll die GPU-Maschine nach Neustart unbeaufsichtigt dienen, muss ein headless Host mit sicherem Schlüssel- und Vault-Zugriff separat entworfen werden.

## Beurteilung

Die grundlegenden Bausteine sind bereits da; das ist keine Neuentwicklung eines VPNs und auch keine neue Chat- oder Modellpipeline. Die wesentliche neue Arbeit liegt in einer **berechtigungsgeprüften Inference-Freigabe zwischen Vaults**, einem iroh-Protokoll für Inference-Requests und dem Einhängen dieses Zugangs in die vorhandene Provider-UX.

Der sinnvollste nächste Schritt ist der 3–5-Personentage-Spike. Er sollte auf dem bestehenden iroh-Endpoint einen OpenAI-kompatiblen Testserver auf `localhost` erreichen, Modellantworten streamen und den Request sowohl bei Direktverbindung als auch über Relay-Fallback unterbrechen können. Dabei muss auch verifiziert werden, wie Provider-Einrichtung und erste Datenfreigabe in der bestehenden UI aussehen können. Danach kann die Aufwandsschätzung auf etwa ±15 % präzisiert und die eigentliche Feature-Spec geschrieben werden.

## Quellen

- HaexVault Spec 055, bestehender OpenAI-kompatibler Provider: `specs/055-extension-model-access/`
- HaexVault Spec 056, iroh-Dateiprotokoll und Cross-Vault-Freigaben: `specs/056-file-access-sharing/`
- HaexVault Spec 057, zusätzliche iroh-Protokolle und Cross-Vault-Authentisierung: `specs/057-extension-peer-channels/`
- HaexVault Spec 128, mehrere OpenAI-kompatible Provider pro Vault: `specs/128-provider-accounts/`
- [iroh FAQ](https://docs.iroh.computer/about/faq): QUIC, direkte Verbindung/Relay-Fallback und E2E-Verschlüsselung
- [iroh NAT Traversal](https://docs.iroh.computer/concepts/nat-traversal): direkte Verbindung und Relay-Fallback
- [llama.cpp Server API](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md): Modelle, OpenAI-kompatible Chat Completions und Streaming
