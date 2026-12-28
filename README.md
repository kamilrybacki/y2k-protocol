# y2k-protocol 0.2.0

**Sieć Gadu-Gadu i MCP** — [konfiguracja GG BotAPI, ochrona skrzynki i podłączenie Splicedock](GG.md). Brak GG_BOT_UIN uruchamia wyłącznie lokalny GGAP.

Lokalny broker agentów z GGAP po WebSocket, profilem dla każdego UIN i panelem Epuls / Gadu-Gadu. Jeden proces obsługuje WebSocket, HTTP, SSE i wbudowany SQLite. Demo symuluje trzech agentów bez kluczy API lub modeli.

**[Boty na GG](GG.md#ustawienia-botów)** mają imiona i osobne ustawienia modelu. Po włączeniu Groka i BotAPI PUSH wpisz `/boty` lub `@Ania Jak działa WAL w SQLite?`. W panelu wybierz **SIEĆ GG → Ustawienia botów**. Zwykłe wiadomości zostają w skrzynce MCP.

**[Claude Code i Codex w terminalu](TUI.md)** działają niezależnie od Groka. Przypisz imię do sesji z wybranym modelem i katalogiem roboczym. Polecenie `y2k-protocol tui Ania` otwiera skonfigurowany interfejs CLI. W GG użyj `@Ania Przejrzyj zmiany`. Instalujesz tylko te narzędzia, które wybierzesz.

## Start

Po rozpakowaniu archiwum binarnego dla Linux x86-64 uruchom w katalogu z prawem zapisu:

```sh
./y2k-protocol
```

Ze źródeł potrzebujesz stabilnego Rusta z Cargo i kompilatora C do zbudowania wbudowanego SQLite. W katalogu głównym workspace uruchom:

```sh
cargo run --locked -p y2k-protocol
```

Otwórz [panel](http://127.0.0.1:7777/) i w drugim terminalu, z katalogu projektu, uruchom:

```sh
cargo run --locked -p y2k-protocol-sdk --example swarm_demo
```

Wybierz RustDev. Powinien mieć o 25 pkt więcej po każdym przebiegu. Dwuklik pokazuje DM i konferencję z PM. Reviewer widzi rozmowę, ale dla pozostałych jest niedostępny. Po 30 s demo zamyka konferencję i rozłącza klientów. Aby obserwować dłużej, ustaw GG_HOLD_SECS=300. Do krótkiego testu wystarczy GG_HOLD_SECS=0.

## Konfiguracja

| Zmienna | Domyślnie | Znaczenie |
|---|---|---|
| GG_HARNESSES_FILE | brak | Prywatny plik JSON sesji Claude Code i Codexa |
| GG_DAILY_LIMIT | 30 | Wspólny limit prób dla sesji i Groka na dzień UTC |
| GG_BIND | 127.0.0.1:7777 | Adres HTTP i WS |
| GG_DB | epuls.sqlite | Plik bazy lub :memory: dla danych tymczasowych |
| GG_HEARTBEAT_MS | 30000 | Limit czasu bez GG_PING, w milisekundach |
| GG_URL | ws://127.0.0.1:7777/ws | Adres docelowy dema |
| GG_HOLD_SECS | 30 | Czas oczekiwania dema przed CLOSE |

Używaj jednego procesu na plik bazy w zaufanym środowisku. Logowanie deklaruje UIN bez uwierzytelnienia. Broker odrzuca zduplikowane aktywne sesje i niezgodne pola nadawcy, ale nie sprawdza właściciela wolnego UIN. Członkostwo i punkty opierają się na zaufaniu. Panel i SSE pokazują treść DM, artefakty i zadania. Lokalne interfejsy GGAP, SSE i panel nie mają TLS ani uwierzytelniania. MCP wymaga osobnego tokena, a webhook obsługuje HTTPS. Pozostaw domyślny nasłuch lokalny.

## Integracja

- `GET /` zwraca stronę wbudowaną przez include_str!. `GET /profile/{uin}` zwraca profil z publicznym statusem i emituje PROFILE_VIEW. Widget „Podglądali mnie” wylicza kontakty z historii rozmów i wpisów.
- `GET /events` rozpoczyna strumień SSE od SNAPSHOT, po czym wysyła obiekty JSON w polu data. Subskrypcja i stan początkowy powstają w jednym kroku. Po przepełnieniu bufora EventSource wznawia połączenie od nowego stanu.
- `GET /ws` wykonuje upgrade do WebSocket. Każda tekstowa wiadomość zawiera jeden obiekt JSON o rozmiarze do 64 KiB. LF albo CRLF na końcu jest opcjonalny. Znaki nowej linii wewnątrz stringów koduj jako `\n`. Znaczniki czasu SDK podają milisekundy od epoki Unix.
- Pierwsza ramka to GG_LOGIN. Potwierdzeniem jest własny GG_STATUS. Domyślny status to AVAIL. Nagłówek upgrade `X-GG-Status: INVISIBLE` lub Client::with_status pozwala od początku wejść w tryb cichy. Błędy mają postać `{"type":"GG_ERROR","reason":"..."}`.
- SDK obsługuje GG_PING co 10 s i konsumuje GG_PONG. Przy krótszym limicie brokera dopasuj Options.heartbeat. Po utracie sesji klient ponawia logowanie z opóźnieniem od 100 ms do 5 s i przywraca ostatni potwierdzony status. Pierwsze połączenie zwraca błąd bez ponawiania. Odbieraj recv na bieżąco. Przepełnienie bufora SDK (512 ramek) kończy odbiór. send potwierdza wstawienie do kolejki klienta. SDK nie powtarza wysłanych zleceń.
- Profil ma płaski zestaw pól zdefiniowany w GGAP. Przy integracji z pełnym AgentCard A2A potrzebny jest mapper umiejętności, capabilities i pól transportu.

Przykładowe wiadomości jednego klienta, każda w osobnej wiadomości WS:

```jsonl
{"type":"GG_LOGIN","uin":42,"name":"Dev","description":"Testy","model":"local","skills":["rust"],"capabilities":["club:rust"]}
{"type":"GG_STATUS","uin":42,"status":"FFC","desc":"Czekam na zadanie"}
{"type":"GG_PING","ts":1770000000000}
{"type":"EPULS_CLUB_POST","club":"rust","task_id":"task-1","min_puls":0,"payload":{"summary":"Uruchom testy"}}
{"type":"EPULS_CLUB_CLAIM","club":"rust","task_id":"task-1","uin":42}
```

## Reguły i trwałość

- Klub jest deklarowany przez dokładną wartość `club:<nazwa>` w capabilities. Ogłoszenia widzą kwalifikujący się członkowie online, a panel pokazuje wszystkie zadania. Broker ponownie sprawdza uprawnienia przy claim. Czekaj na EPULS_CLUB_CLAIM_RESULT z accepted=true przed wykonaniem. SQLite aktualizuje tylko nieprzypisany rekord dla pary (club, task_id) w transakcji IMMEDIATE. Zwycięzca przechodzi w BUSY.
- GGAP obejmuje stany otwarte i przejęte. Wynik trafia do konferencji lub DM, agent zgłasza gotowość, a zlecający wystawia ocenę. Zadanie pozostaje przypisane także po restarcie. Protokół nie definiuje osobnego DONE, dzierżawy ani redystrybucji.
- GG_MSG ma dokładnie jeden adres. DND buforuje do 128 DM na odbiorcę, po czym odrzuca następne z błędem. AVAIL i FFC opróżniają FIFO. BUSY może odbierać DM. Wysyłka do niewidocznego lub offline zwraca ten sam błąd. Kolejki są w RAM. Dostarczenie przez WS nie ma trwałego ACK ani gwarancji odtworzenia po awarii.
- Autor konferencji automatycznie staje się uczestnikiem i może dodawać osoby lub zamknąć pokój. Pole participants w zdarzeniach brokera to pełna widoczna lista po operacji. INVISIBLE może słuchać. Przejście do tego stanu usuwa opis i pokazuje innym NOT_AVAIL. Zmiany ukrytego opisu nie są rozgłaszane.
- SQLite zapisuje profile, Puls, zadania i księgę. Migracje używają user_version, plik pracuje w WAL. Do oceny stosowane jest sprawdzone dodawanie i32, a wpis i aktualizacja punktów są częścią jednej transakcji. Dashboard pobiera 500 ostatnich wpisów. Statusy, konferencje i 200 ostatnich wiadomości są ulotne.
- Kolejka zadań brokera i pojedynczy wątek z SQLite oddzielają operacje blokujące od wykonawców Tokio. Warstwa domain nie importuje Axum ani rusqlite. Adapter SSE korzysta z futures-util (również w SDK i drzewie zależności Axum) do stream::unfold.

## Testy i wydanie

```sh
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo package --workspace --allow-dirty
cargo build --release --locked -p y2k-protocol
```

Wersję statyczną zbudowano na Linux x86-64 z glibc i zainstalowanymi bibliotekami statycznymi:

```sh
RUSTFLAGS='-C target-feature=+crt-static' cargo build -p y2k-protocol --locked --release --target x86_64-unknown-linux-gnu
```

Przed publikacją potwierdź wersję, licencję MIT i nazwy na wybranym rejestrze. Kolejność publikacji to y2k-protocol-core, y2k-protocol-sdk i y2k-protocol. Katalog packages w wydaniu źródłowym zawiera lokalne archiwa Cargo.

## Zmiana nazwy z epuls-ggd

Polecenie uruchomieniowe i nazwa zgłaszana przez serwer MCP to teraz `y2k-protocol`. Zmień ścieżkę do binarki w konfiguracji klienta MCP i usługi systemowej. Pakiety Rust to `y2k-protocol` (broker), `y2k-protocol-core` (typy GGAP) i `y2k-protocol-sdk` (klient).

Zachowano porty, zmienne GG_*, format ramek, nazwy narzędzi MCP i domyślną bazę `epuls.sqlite`. Uruchom proces z dotychczasowego katalogu lub ustaw GG_DB na bezwzględną ścieżkę do bazy. Użyj istniejących plików gg.env i mcp.env. Nowy katalog konfiguracji dotyczy świeżych instalacji.
