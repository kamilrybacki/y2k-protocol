#!/usr/bin/env bash
# Interactive local configuration. No network calls.
set -euo pipefail
umask 077
dir="${1:-$HOME/.config/y2k-protocol}"
mkdir -p "$dir"
if [[ -e "$dir/gg.env" || -e "$dir/mcp.env" ]]; then
  echo "Istniejąca konfiguracja w $dir. Nie nadpisuję plików." >&2
  exit 1
fi
read -r -p 'Numer GG bota: ' bot
read -r -p 'Twój prywatny numer GG: ' owner
if [[ ! $bot =~ ^[1-9][0-9]{0,8}$ || ! $owner =~ ^[1-9][0-9]{0,8}$ || $bot == "$owner" ]]; then
  echo 'Potrzebne są dwa różne numery GG.' >&2
  exit 1
fi
read -r -p 'Login BotAPI (Enter dla samego odbioru): ' login
password=
if [[ -n $login ]]; then
  read -rs -p 'Hasło BotAPI (nie hasło do komunikatora): ' password
  echo
  [[ -n $password ]] || exit 1
fi
read -r -p 'Ścieżka do fullchain.pem (Enter dla lokalnego proxy): ' cert
if [[ -n $cert ]]; then
  read -r -p 'Ścieżka do klucza TLS w PEM: ' key
  [[ -r $cert && -r $key ]] || { echo 'Brak plików TLS.' >&2; exit 1; }
fi
random_hex() { od -An -N32 -tx1 /dev/urandom | tr -d '[:space:]'; }
token=$(random_hex)
hook=$(random_hex)
set -C
printf 'export GG_MCP_TOKEN=%q\n' "$token" >"$dir/mcp.env"
{
  printf 'export GG_BOT_UIN=%q\nexport GG_OWNER_UIN=%q\n' "$bot" "$owner"
  printf 'export GG_HOOK_SECRET=%q\nexport GG_MCP_TOKEN=%q\n' "$hook" "$token"
  printf 'export GG_BOT_LOGIN=%q\nexport GG_BOT_PASSWORD=%q\n' "$login" "$password"
  if [[ -n $cert ]]; then
    printf 'export GG_TLS_CERT=%q\nexport GG_TLS_KEY=%q\nexport GG_HOOK_BIND=0.0.0.0:7778\n' "$cert" "$key"
  fi
} >"$dir/gg.env"
printf 'Zapisano %s/gg.env i %s/mcp.env. Dalsze kroki znajdziesz w GG.md.\n' "$dir" "$dir"
