#!/usr/bin/env bash
# Offline wrapper for a dedicated GG number already activated in BotAPI.
set -euo pipefail
set +x
umask 077
dir="${1:-$HOME/.config/y2k-protocol}"
if [[ -e "$dir/grok.env" || -L "$dir/grok.env" ]]; then
  echo "Plik grok.env już istnieje. Nie nadpisuję go." >&2
  exit 1
fi
if [[ ! -e "$dir/gg.env" ]]; then
  echo "Najpierw aktywuj osobny numer na https://boty.gg.pl/rejestracja/ i przygotuj login i hasło PUSH."
  "$(dirname "$0")/setup-gg.sh" "$dir"
fi
for field in GG_BOT_LOGIN GG_BOT_PASSWORD; do
  if ! grep -Eq "^export ${field}=.+" "$dir/gg.env" || grep -Fqx "export ${field}=''" "$dir/gg.env"; then
    echo "Uzupełnij $field w gg.env. Grok wymaga PUSH." >&2
    exit 1
  fi
done
name=Ania
model=grok-4.7
if [[ -t 0 ]]; then
  read -r -p 'Imię pierwszego bota [Ania]: ' name
  read -r -p 'Identyfikator modelu [grok-4.7]: ' model
  name=${name:-Ania}
  model=${model:-grok-4.7}
  if [[ ! "$name" =~ ^[[:alpha:]]+(-[[:alpha:]]+)*$ || ${#name} -gt 32 ||
        ! "$model" =~ ^grok-[a-zA-Z0-9._-]{1,95}$ ]] ||
        grep -Eiq '^(grok|boty|ping)$' <<< "$name"; then
    echo "Nieprawidłowe imię lub model. Sprawdź GG.md." >&2
    exit 1
  fi
fi
admin=$(od -An -N32 -tx1 /dev/urandom | tr -d '[:space:]')
echo "Pytania do botów będą wysyłane do płatnego API Groka."
read -rs -p 'Klucz API z https://console.x.ai/ (ukryty): ' key
echo
if [[ -z "$key" || "$key" =~ [[:space:]] ]]; then
  echo "Niepoprawny klucz." >&2
  exit 1
fi
set -C
{
  printf 'export GG_GROK=1\nexport XAI_API_KEY=%q\n' "$key"
  printf 'export GG_BOT_NAME=%q\nexport GG_GROK_MODEL=%q\n' "$name" "$model"
  printf 'export GG_SETTINGS_TOKEN=%q\nexport GG_GROK_DAILY_LIMIT=30\n' "$admin"
} > "$dir/grok.env"
unset key admin
printf 'Wczytaj konfigurację w powłoce brokera i uruchom go ponownie.\nsource %q\nsource %q\n' "$dir/gg.env" "$dir/grok.env"
echo 'Ustaw adres PULL według GG.md. Wyślij /ping, a potem /boty. Imiona i modele zmienisz w zakładce SIEĆ GG.'
