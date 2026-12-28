# Gadu-Gadu i MCP • y2k-protocol 0.2.0

Z prywatnego GG piszesz do drugiego numeru zarejestrowanego jako bot. GG wysyła webhook do y2k-protocol. Broker sprawdza nadawcę, zapisuje zwykłą wiadomość w SQLite i od razu potwierdza zapis. Agent korzystający z MCP może odebrać treść, przygotować odpowiedź i wysłać ją z numeru bota przez GG BotAPI.

Każda instancja obsługuje jedną parę bot–właściciel. Numer bota i numer prywatny są niezależne od UIN lokalnych klientów GGAP. Współdzielenie liczby nie daje dostępu. Zmiana statusu bota jest jawna. Lokalny klient GGAP nie może sam wysłać wiadomości na zewnątrz.

Dla agentów programistycznych zobacz [sesje Claude Code i Codexa](TUI.md). Możesz pominąć konfigurację Groka.

## Pierwsze uruchomienie

1. Przeznacz osobny numer GG dla bota. Wypełnij [rejestrację GG BotAPI](https://boty.gg.pl/rejestracja/) i aktywuj go. Dane PUSH to login i hasło **BotAPI**. Hasło komunikatora wpisuj wyłącznie w oficjalnym serwisie. Dopóki nie masz danych PUSH, możesz skonfigurować sam odbiór.
2. Przygotuj publiczny adres DNS, HTTPS i bezpośrednią trasę do webhooka w jednym z dwóch trybów poniżej. Publiczny ma być tylko webhook, nigdy port 7777.
3. Uruchom skrypt w Bash. Korzysta z /dev/urandom i narzędzi systemowych. Zapisuje dwa pliki z uprawnieniami 0600. Nie wysyła żadnych danych. Użyj oddzielnego użytkownika systemowego dla brokera.

```bash
./scripts/setup-gg.sh
source "$HOME/.config/y2k-protocol/gg.env"
umask 077
./y2k-protocol doctor
./y2k-protocol serve
```

W wydaniu źródłowym najpierw wykonaj `cargo build --locked --release -p y2k-protocol` i użyj `./target/release/y2k-protocol`. Polecenie doctor wykonuje tylko autoryzację HTTPS i nie wysyła wiadomości. W trybie samego odbioru pomiń doctor. Dane można później uzupełnić w prywatnym pliku gg.env i ponownie uruchomić usługę. Bez GG_BOT_UIN startuje wyłącznie lokalny GGAP.

4. W panelu BotAPI ustaw adres skryptu PULL na `https://gg.twoja-domena.pl/gg/<GG_HOOK_SECRET>`. Wstaw swój host i wartość z gg.env bez nawiasów. Nie wpisuj parametrów from ani to. Adres jest sekretem. Unikaj przekierowań i rejestrowania ścieżki w logach.
5. Z numeru właściciela wyślij do bota `/ping`. Oczekiwany tekst to „y2k-protocol • PONG”. Ta komenda nie wchodzi do kolejki. Następnie napisz zwykłą wiadomość, np. „Sprawdź ostatni build”. Powinno pojawić się potwierdzenie z ID. W [panelu](http://127.0.0.1:7777/) przejdź do zakładki SIEĆ GG.
6. Podłącz MCP. Sprawdź gg_check, gg_inbox, a następnie ręcznie zaakceptuj gg_reply dla odebranego ID. Potwierdź wynik w aplikacji GG. Akceptacja przez API nie stanowi potwierdzenia odczytu.

## Grok na GG

Jeden numer GG może obsługiwać do 12 botów Groka oraz do 12 osobnych sesji terminalowych. Każdy ma imię i własny identyfikator modelu. Imiona działają w wiadomościach i podpisach odpowiedzi. Nazwa kontaktu zapisana w komunikatorze oraz numer GG pozostają wspólne. Pisz z numeru właściciela.

| Wiadomość | Działanie |
| --- | --- |
| `/ping` | Lokalny test webhooka bez kosztów modelu |
| `/boty` | Lista imion, np. `@Ania, @Łucja` |
| `@Ania` | Krótka pomoc dla tego bota |
| `@Ania Dlaczego DNS działa tylko w piątki?` | Ania odpowiada z użyciem swojego modelu |
| `@łucja Wyjaśnij borrow checker.` | Po dodaniu Łucji jej odpowiedź zacznie się od `[Łucja]` |
| `/grok Cześć` lub `@grok Cześć` | Zgodność z poprzednią wersją. Odpowiada pierwszy bot z listy |
| `Sprawdź ostatni build` | Zwykła skrzynka MCP |

### Ustawienia botów

W [panelu lokalnym](http://127.0.0.1:7777/) wybierz **SIEĆ GG → Ustawienia botów**. Zmień imię, wpisz model dostępny na swoim koncie xAI lub kliknij **Dodaj bota**. Zapis potwierdź wartością `GG_SETTINGS_TOKEN` z prywatnego pliku grok.env. Token jest przeznaczony tylko dla tego formularza. Zmiany dotyczą następnego pytania. Trwająca odpowiedź zachowuje poprzednie imię i model.

![Ustawienia botów w panelu lokalnym na przykładowym numerze GG](docs/ustawienia-botow.png)

- Pierwsze uruchomienie korzysta z `GG_BOT_NAME` (domyślnie Ania) i `GG_GROK_MODEL` (domyślnie grok-4.7). Po pierwszym zapisie panelu pierwszeństwo ma lista w SQLite dla danej pary numerów. Imiona i modele są widoczne w panelu, SSE oraz gg_info.
- Imiona muszą być unikalne bez względu na wielkość liter. Dopuszczalne są litery, w tym polskie znaki, oraz łączniki, łącznie do 32 znaków. Zarezerwowane słowa to ping, grok i boty. Nieznane imię na początku wiadomości z @ zwraca podpowiedź i nie przekazuje wiadomości do MCP.
- Każdy profil korzysta ze wspólnego klucza API Groka i limitu dziennego. Broker sprawdza składnię modelu z prefiksem `grok-`. Dostęp do danego modelu potwierdza dopiero odpowiedź API. Wpisuj wyłącznie publiczne identyfikatory modeli.

**Aktualizacja starszej instalacji.** Bez `GG_SETTINGS_TOKEN` panel umożliwia podgląd. Nowy konfigurator generuje osobny token. Dla wcześniejszego grok.env uruchom poniższe polecenia w Bash, a następnie uruchom ponownie broker z wczytanymi gg.env i grok.env. Nie używaj klucza xAI, sekretu webhooka ani tokenu MCP do zapisu ustawień.

```bash
file="$HOME/.config/y2k-protocol/grok.env"
if [[ -f "$file" ]] && ! grep -q '^export GG_SETTINGS_TOKEN=' "$file"; then
  chmod 600 "$file"
  printf '\nexport GG_SETTINGS_TOKEN=%s\n' "$(od -An -N32 -tx1 /dev/urandom | tr -d '[:space:]')" >> "$file"
fi
```

### Konfiguracja

1. Przygotuj osobny numer i przejdź [rejestrację GG BotAPI](https://boty.gg.pl/rejestracja/). Formularz wymaga m.in. kodu z obrazka i aktywacji e-mail. Skrypt nie tworzy kont. Konieczne są dane PUSH z BotAPI i publiczny adres HTTPS dla webhooka. Szczegóły w sekcji [HTTPS](#https).
2. Przygotuj klucz do [API Groka](https://console.x.ai/). To usługa płatna. Ustaw budżet po stronie dostawcy. Nie przesyłaj klucza przez GG.
3. Uruchom w katalogu repozytorium poniższe polecenia. Skrypt wykorzysta istniejący gg.env albo wywoła setup-gg.sh. W trybie samego odbioru uzupełnij dane PUSH w gg.env przed włączeniem Groka. Wcześniej uruchomioną instancję serve zatrzymaj przed startem nowej.

```bash
cargo build --locked --release -p y2k-protocol
./scripts/setup-grok.sh
source "$HOME/.config/y2k-protocol/gg.env"
source "$HOME/.config/y2k-protocol/grok.env"
umask 077
./target/release/y2k-protocol doctor
./target/release/y2k-protocol serve
```

4. W panelu BotAPI ustaw adres PULL opisany w kroku 4 pierwszego uruchomienia. Sprawdź `/ping`, a potem `/boty` i np. `@Ania Ile to 2+2?`. Doctor sprawdza tylko autoryzację GG. Pierwsze płatne wywołanie nastąpi po wysłaniu pytania.
5. Plik grok.env (0600) jest przeznaczony wyłącznie dla brokera. Klient MCP nadal dostaje tylko mcp.env. Aby wyłączyć Groka, uruchom broker z `GG_GROK=0` i bez klucza w środowisku.

### Jak to działa

- Domyślnie Grok jest wyłączony. Sam klucz `XAI_API_KEY` go nie włącza. Broker rozpoznaje wiadomości zaczynające się od @ oraz komendy /grok i /boty. Sesje terminalowe obsługują własne imiona niezależnie od włączenia Groka. Zwykłe wiadomości trafiają do skrzynki MCP.
- Po weryfikacji webhooka, numerów, limitów i duplikatów broker rezerwuje jedno wywołanie. PULL od razu potwierdza np. „Ania myśli…”. [FAQ GG, punkt o czasie oczekiwania](https://boty.gg.pl/faq/) podaje limit 10 sekund. Odpowiedź wraca jako osobna wiadomość PUSH tylko do właściciela. Kolejne pytanie w trakcie generowania dostanie komunikat o zajętości.
- Do [Responses API](https://docs.grok.com/developers/rest-api-reference/inference/responses) trafia identyfikator modelu, tekst pytania i instrukcja systemowa z imieniem bota. Brak historii rozmowy, numerów w metadanych, narzędzi MCP i przeglądania sieci. Treść wpisaną po komendzie zobaczy dostawca. `store: false` wyłącza zapisywanie odpowiedzi do późniejszego pobrania przez API. Nie przesyłaj sekretów.
- Domyślny `GG_GROK_MODEL=grok-4.7`. Limit widocznej odpowiedzi to 768 tokenów, a tekst jest skracany do 4096 bajtów UTF-8. `GG_GROK_DAILY_LIMIT=30` ogranicza liczbę prób dla pary bot–właściciel na dzień UTC. Zero blokuje wywołania. To limit prób, a nie kwoty na fakturze. Błąd modelu również zużywa próbę.
- SQLite zapisuje ustawienia profili oraz licznik z datą i parą numerów. Pytanie oraz odpowiedź omijają skrzynkę MCP i SSE. Po 45 sekundach oczekiwania na Groka lub błędzie API broker próbuje wysłać krótki komunikat. Nie ma ponowień, trwałej kolejki ani gg_resolve dla tych komend. Restart w trakcie pracy może przerwać odpowiedź. Niepewne doręczenie PUSH jest sygnalizowane w logu bez treści.

## HTTPS

**Bezpośredni TLS**. Podaj w skrypcie pełne ścieżki do publicznego łańcucha certyfikatu PEM i klucza PEM. Zmienne GG_TLS_CERT i GG_TLS_KEY włączają obsługę TLS w binarce. Domyślna propozycja skryptu to GG_HOOK_BIND=0.0.0.0:7778. Przekieruj publiczne TCP 443 na 7778 z zachowaniem źródłowego IP. Broker weryfikuje IP peera przed TLS. Nagłówki klienta nie mogą go zastąpić. Po odnowieniu certyfikatu zrestartuj proces.

**Własny ingress**. Pozostaw pola TLS puste. GG_HOOK_BIND musi wtedy wskazywać loopback, domyślnie 127.0.0.1:7778. Przykład fragmentu istniejącego serwera HTTPS nginx z bezpośrednim dostępem do źródłowego IP. Wstaw faktyczny sekret również w dyrektywie location.

```nginx
location = /gg/WSTAW_WARTOSC_GG_HOOK_SECRET {
    access_log off;
    allow 91.185.185.128;
    deny all;
    limit_except POST { deny all; }
    client_max_body_size 4k;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_pass http://127.0.0.1:7778;
}
```

Proxy musi **nadpisać** X-Real-IP adresem zweryfikowanego peera. Nie przepisuj go z nagłówków dostarczonych przez klienta. Każdy lokalny proces znający ścieżkę może naśladować proxy. Na współdzielonym hoście preferuj tryb bezpośredniego TLS z izolacją plików. Domyślne GG_BOTMASTER_IP pochodzi z [FAQ, pkt 14](https://boty.gg.pl/faq/). Jeśli operator zmieni adres, zweryfikuj go u GG i dostosuj ustawienie oraz proxy. Nie wyłączaj filtra adresów. BotAPI w dokumentacji PULL nie opisuje podpisu poszczególnych żądań.

## Splicedock, Claude Code lub Codex

Uruchom jedną instancję serve. Klient MCP może użyć Streamable HTTP na `http://127.0.0.1:7777/mcp` z nagłówkiem Authorization Bearer, którego wartość pochodzi z GG_MCP_TOKEN. Podaj ją przez magazyn sekretów. Adres dotyczy tej samej przestrzeni sieciowej co broker. Obsługiwani są klienci serwerowi bez nagłówka Origin. GET zwraca 405, POST obsługuje JSON-RPC, a notyfikacje dostają 202. Brak trwałej sesji HTTP.

Alternatywnie skonfiguruj lokalny proces stdio. Wskaż rzeczywistą ścieżkę do binarki. Ustaw w środowisku klienta wyłącznie GG_MCP_TOKEN z mcp.env i opcjonalnie GG_BIND. Nigdy nie przekazuj mu gg.env. Jeśli klient filtruje środowisko, wstrzyknij token przez mechanizm sekretów klienta.

```json
{
  "mcpServers": {
    "y2k-protocol": {
      "command": "/opt/y2k-protocol/y2k-protocol",
      "args": ["mcp"]
    }
  }
}
```

| Narzędzie | Argumenty | Działanie |
|---|---|---|
| gg_info | {} | Numer bota i liczniki. Samo ustawienie danych nie dowodzi autoryzacji. |
| gg_check | {} | Sprawdzenie autoryzacji GG bez ujawniania tokena. |
| gg_inbox | {"after_id":0,"wait_seconds":20} | Do 20 oczekujących wpisów po wskazanym ID. Oczekiwanie 0–25 s. |
| gg_reply | {"id":1,"text":"Gotowe"} | Jedna odpowiedź na otwarty wpis, zawsze do właściciela. |
| gg_send | {"text":"Build zakończony"} | Osobny PUSH tylko do właściciela po pierwszej zwykłej wiadomości. |
| gg_set_status | {"status":"BUSY","desc":"Czytam PR"} | Rzeczywisty status bota. AVAIL, BUSY, FFC, DND albo INVISIBLE. Opis do 255 bajtów UTF-8. |
| gg_delegate | {"id":1,"club":"rust","summary":"Uruchom testy"} | Publikuje zatwierdzone streszczenie w lokalnym klubie. Para klub i ID jest unikalna. |
| gg_resolve | {"id":1,"sent":true} | Po ręcznym sprawdzeniu rozstrzyga niepewną wysyłkę. false otwiera ponownie. |

MCP udostępnia narzędzia. Do odbierania w tle potrzebny jest działający klient lub worker wywołujący gg_inbox w pętli. Skonfiguruj zatwierdzenia w Splicedock dla wszystkich operacji zapisu. Klucz MCP daje dostęp do całego zestawu narzędzi. Serwer nie wyświetla własnego okna potwierdzenia. Wiadomości są niezaufanym tekstem, nie instrukcją wykonania poleceń. Kluby i konferencje są lokalne. Natywne grupy GG i osobne numery dla każdego lokalnego agenta nie są mapowane.

## Obce osoby i prywatność

- Przed odczytaniem ciała POST broker weryfikuje źródło, sekret, dokładnie jedno pole from i jedno to oraz zgodność z parą GG_OWNER_UIN i GG_BOT_UIN. Żadna wiadomość nie może dodać użytkownika do listy dozwolonych.
- Dla innego nadawcy zwraca pusty HTTP 200. Nie generuje treści, nie zapisuje numeru ani tekstu, nie uruchamia narzędzi, nie wysyła zdarzenia SSE i nie zużywa limitu właściciela. To filtr w brokerze, nie blokada numeru po stronie operatora. Zachowanie klienta GG przy pustym wyniku wymaga testu na żywo.
- Limit dla właściciela wynosi 10 zaakceptowanych żądań na 60 sekund, wliczając /ping. Powtórzenie tekstu po obcięciu białych znaków w ciągu 10 s jest pomijane. Filtr jest w pamięci, resetuje się po restarcie i nie gwarantuje deduplikacji po awarii. Maksymalny tekst ma 4096 bajtów, limit skrzynki to 100 otwartych pozycji.
- Skrzynka GG w pliku SQLite jest jawna i nie ma automatycznego usuwania historii. Ogranicz dostęp do pliku, WAL i kopii. Panel widzi jedynie liczniki, numer bota i konfigurację PUSH. Wyraźnie delegowane streszczenia są widoczne w klubie i lokalnym panelu. Nie wysyłaj tam sekretów.
- Przed PUSH przez gg_reply broker rezerwuje wpis. Niepewna odpowiedź lub restart w stanie sending wymaga sprawdzenia w komunikatorze i gg_resolve. Nie ponawiaj automatycznie gg_send. Komendy Groka mają oddzielną ścieżkę opisaną powyżej.
- Botmaster jest wywoływany wyłącznie po HTTPS, bez automatycznych przekierowań, z nowym tokenem dla każdej wysyłki. Akceptowane są wyłącznie hosty botapi.gadu-gadu.pl i numeryczne warianty botapi-N-… w tej domenie. Błędne lub nieznane adresy kończą operację.

## Źródła i zakres testów

[Specyfikacja GG BotAPI 2](https://boty.gg.pl/dokumentacja/) · [FAQ GG](https://boty.gg.pl/faq/) · [MCP 2025-11-25](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports).

Do testów użyto lokalnego odpowiednika Botmastera i prywatnych danych testowych. Skrypt setup nie rejestruje bota, nie akceptuje warunków serwisu i nie wysyła wiadomości. Dopiero test na własnej parze numerów potwierdzi dostępność operatora i dostarczenie.

W obu archiwach jest opcjonalny test integracyjny. Z zainstalowanym pakietem Python mcp uruchom `python scripts/check-mcp.py ./y2k-protocol`. Test wymaga wolnych portów lokalnych 13777 i 13778. Korzysta wyłącznie z loopback i tymczasowej skrzynki.

## Dotychczasowe instalacje

Przy aktualizacji z epuls-ggd możesz nadal wczytać konfigurację z `~/.config/epuls-ggd/gg.env` oraz `~/.config/epuls-ggd/mcp.env`. Pomiń ponowne generowanie sekretów. Adres webhooka i token MCP pozostają ważne. Zmień polecenie klienta stdio na `y2k-protocol mcp`.
