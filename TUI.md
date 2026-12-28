# Gadu-Gadu jako kanał sesji terminalowej

Na jeden numer GG możesz pisać do wielu sesji. Na przykład `@Ania Przejrzyj diff` uruchamia obsługę w Claude Code, a `@Łukasz Wyjaśnij ostatnią awarię testów` trafia do wskazanego wątku Codexa. Imiona wybierasz sam. Odpowiedź wraca jako wiadomość PUSH podpisana imieniem. `/boty` pokazuje dostępne imiona. Wiadomości bez adresata trafiają do dotychczasowej skrzynki MCP.

![Lokalny panel z dwiema przykładowymi sesjami i testowym połączeniem kanału](docs/terminal-gg.png)

## Przygotowanie

1. Zainstaluj wybrane narzędzia `claude` i/lub `codex` w PATH. Zaloguj się do nich zwykłym sposobem na komputerze uruchamiającym sesje. Upewnij się, że możesz pracować w wybranych repozytoriach. Przygotuj osobne katalogi lub worktree dla równoległych zmian.
2. Skonfiguruj [numer bota, webhook HTTPS i PUSH](GG.md#pierwsze-uruchomienie). Do samych sesji terminalowych wystarczy gg.env. Nie potrzebujesz grok.env ani klucza xAI.
3. Dla Codexa wybierz istniejący zapisany wątek z tego samego katalogu i profilu użytkownika. Jeśli go nie masz, zacznij pracę w `codex`, zakończ pierwszą turę i skopiuj UUID sesji z polecenia wznowienia. Zamknij poprzednią instancję przed przełączeniem na wspólny App Server. Dla Claude można utworzyć nowy UUID w konfiguratorze.
4. W katalogu repozytorium zbuduj binarkę i skonfiguruj przynajmniej jedną sesję. Konfigurator Bash działa lokalnie i nie uruchamia modeli.

```bash
cargo build --locked --release -p y2k-protocol
./scripts/setup-tui.sh
```

W każdym terminalu używanym niżej ustaw ścieżkę do konfiguracji i dodaj binarkę do PATH. Poniższe polecenia zakładają, że bieżący katalog to katalog repozytorium.

```bash
export PATH="$PWD/target/release:$PATH"
export GG_HARNESSES_FILE="$HOME/.config/y2k-protocol/harnesses.json"
```

## Uruchomienie

**Terminal brokera.** Wczytaj dane GG tylko w tym procesie. Użyj stałego katalogu roboczego z prywatną bazą lub ustaw GG_DB.

```bash
umask 077
source "$HOME/.config/y2k-protocol/gg.env"
export GG_DB="$HOME/.config/y2k-protocol/broker.sqlite"
y2k-protocol doctor
y2k-protocol serve
```

**Claude Code.** W nowym terminalu uruchom poniższe polecenie z imieniem z konfiguratora. Dla istniejącej sesji lub po restarcie dodaj `--resume`.

```bash
y2k-protocol tui Ania
```

Launcher wybiera katalog, model i UUID. Uruchamia `claude` z konfiguracją serwera MCP `y2k` przez stdio. Claude sam uruchamia podproces `y2k-protocol channel`. W trybie podglądu [Claude Code Channels](https://code.claude.com/docs/en/channels-reference) własny kanał wymaga flagi `--dangerously-load-development-channels server:y2k`. Launcher dodaje ją tylko dla tego serwera. Przeczytaj komunikat zaufania w terminalu i sprawdź nazwę kanału. Polityka organizacji może blokować funkcję. Zachowane są lokalne pytania o uprawnienia. Kanał udostępnia tylko narzędzie `reply` powiązane z oczekującym identyfikatorem pytania.

Zostaw TUI otwarte, np. w `tmux new -s ania`. Po restarcie brokera uruchom ponownie kanał w Claude lub wznów TUI przez `y2k-protocol tui Ania --resume`. Status połączenia w panelu dotyczy transportu MCP. Nie potwierdza dostępności modelu ani zgody organizacji.

**Codex.** W osobnym terminalu uruchom proces [Codex App Server](https://developers.openai.com/codex/app-server/).

```bash
y2k-protocol app-server Łukasz
```

W kolejnym terminalu podłącz TUI do tego samego serwera i wątku.

```bash
y2k-protocol tui Łukasz
```

Serwer słucha wyłącznie na skonfigurowanym adresie loopback i wymaga tokena. Każde pytanie GG nawiązuje własne połączenie z tym serwerem, wznawia zapisany wątek i sprawdza jego ID, katalog, stan oraz zasady bezpieczeństwa. Obsługiwane są tryby sandboxa `readOnly` i `workspaceWrite` z polityką `on-request` lub `untrusted`. Broker nie zmienia tych uprawnień. Dla zajętego wątku odmawia nowej tury. Do GG trafia wyłącznie wiadomość `agentMessage` z fazą `final_answer` dla właściwego wątku i tury po `turn/completed` ze statusem `completed`. Starszy klient lub model bez tej fazy może dać komunikat o braku odpowiedzi.

**Sprawdzenie z telefonu.** Wyślij z numeru właściciela kolejno `/ping`, `/boty`, a potem np. `@Ania Napisz tylko OK bez używania narzędzi`. Sprawdź nadejście zdarzenia w TUI i odpowiedzi na GG. Powtórz dla Codexa. W zakładce SIEĆ GG zobaczysz statusy. Codex ma połączenie na żądanie, Claude pokazuje stan kanału. Stan zajętości dotyczy obsługi pytania z GG. Pierwsze pytanie może zużyć limit lub środki na koncie dostawcy.

## Ustawienia i granice dostępu

Przykładowy plik lokalny po konfiguracji zawiera poniższe pola. Ścieżki, UUID i modele muszą odpowiadać Twojej instalacji. Pliki tokenów są generowane osobno.

```json
[
  {
    "name": "Ania",
    "harness": "claude",
    "model": "sonnet",
    "workspace": "/home/user/work/project-a",
    "thread": "86727625-26a6-4d67-875b-a123921c0e78",
    "token_file": "/home/user/.config/y2k-protocol/tui-example/0.token"
  },
  {
    "name": "Łukasz",
    "harness": "codex",
    "model": "gpt-5.4",
    "workspace": "/home/user/work/project-b",
    "thread": "7ff2437d-6722-4c79-b7fe-719677db28bf",
    "token_file": "/home/user/.config/y2k-protocol/tui-example/1.token",
    "server": "127.0.0.1:4501"
  }
]
```

- Edytuj plik lokalnie. Po zmianie zrestartuj broker i odpowiednie sesje. Panel pokazuje skonfigurowany model. Ręczna zmiana modelu w TUI nie aktualizuje pliku. Używaj różnych portów dla serwerów Codexa.
- Maksymalnie 12 sesji terminalowych. Imiona muszą być unikalne także względem botów Groka. Nie ma automatycznego przełączania na inny model po błędzie. Ten sam numer obsługuje profile terminalowe oraz opcjonalne profile Groka.
- Łączny budżet prób na parę numerów to `GG_DAILY_LIMIT` (domyślnie 30 dziennie UTC, poprzednia zmienna `GG_GROK_DAILY_LIMIT` pozostaje obsługiwana). Zero blokuje wywołania. Obowiązuje również filtr właściciela i limit wiadomości z GG.md. Każda sesja obsługuje jedno pytanie GG naraz.
- Po 15 minutach broker kończy oczekiwanie. Rozłączenie, timeout i restart mogą zostawić trwającą pracę w terminalu. Sprawdź ją przed ponowieniem. Broker nie wstrzykuje klawiszy, nie ponawia zleceń i nie zatwierdza operacji. Konferencje GGAP pozostają lokalne.
- Osoba mająca kontrolę nad numerem właściciela może zlecać pracę agentowi. BotAPI opiera się tu na poprawnym filtrowaniu źródła i sekrecie webhooka. Zacznij od repozytorium testowego i minimalnych uprawnień. Odpowiedź modelu może ujawnić informacje z sesji. Nie podpinaj wątków z sekretami. Sprawdź narzędzia MCP dostępne w każdym CLI.
- Osobny katalog roboczy nie izoluje uprawnień systemowych. Dla poufnych projektów rozdziel użytkowników systemowych i ogranicz dostęp do plików. Chroń konfigurację i tokeny poza repozytorium. Token App Servera daje dostęp do serwera Codexa. Dedykowany kanał Claude identyfikuje klienta przez token i zadeklarowany katalog, a UUID wybiera lokalny launcher. Panel, kanał i App Server pozostają prywatne. Publiczny jest tylko webhook.
- Broker zapisuje liczniki. Historie rozmów i ewentualne logi narzędzi podlegają ustawieniom CLI. Żeby wyłączyć sesje terminalowe, usuń `GG_HARNESSES_FILE` ze środowiska brokera, zrestartuj broker i zamknij nieużywane procesy.

## Weryfikacja

`cargo test --workspace --locked` obejmuje testy w tests/harnesses.rs. Testy używają rzeczywistego routera HTTP, SQLite i WebSocketów z testowym odbiorcą PUSH oraz symulowanymi klientami modelu. Pełne potwierdzenie dostarczenia przez sieć GG wymaga Twojej pary numerów i zalogowanych narzędzi. W czasie prac uruchomiono CLI Claude Code 2.1.358 i Codex 0.172.0-alpha.2. Obsługa własnych kanałów i protokół WebSocket App Servera mogą zmieniać się między wydaniami.
