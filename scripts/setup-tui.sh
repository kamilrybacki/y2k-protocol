#!/usr/bin/env bash
# Optional, offline bootstrap. Does not launch agents or read their login data.
set -euo pipefail
set +x
umask 077
dir="${1:-$HOME/.config/y2k-protocol}"
mkdir -p "$dir"
dir=$(cd "$dir" && pwd -P)
file="$dir/harnesses.json"
if [[ -e "$file" || -L "$file" ]]; then
  echo 'Plik harnesses.json już istnieje. Edytuj go bezpośrednio.' >&2
  exit 1
fi
# Use a fresh directory on every attempt. Never replace a live credential.
tokens=$(mktemp -d "$dir/tui-XXXXXXXX")
safe_path() {
  [[ "$1" != *'"'* && "$1" != *'\'* && ! "$1" =~ [[:cntrl:]] ]]
}
safe_path "$dir" || exit 1
count=0
rows=''
while (( count < 12 )); do
  read -r -p 'Harness (claude/codex, Enter kończy): ' kind
  [[ -n "$kind" ]] || break
  if [[ "$kind" != claude && "$kind" != codex ]]; then
    echo 'Wybierz claude lub codex.' >&2
    continue
  fi
  read -r -p 'Imię bota: ' name
  read -r -p 'Katalog roboczy: ' workspace
  read -r -p 'Model dostępny w CLI: ' model
  if [[ ! "$name" =~ ^[[:alpha:]]+(-[[:alpha:]]+)*$ || ${#name} -gt 32 ||
        ! "$model" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$ || ! -d "$workspace" ]] ||
        grep -Eiq '^(ping|boty|grok)$' <<< "$name"; then
    echo 'Sprawdź imię, katalog i identyfikator modelu.' >&2
    continue
  fi
  workspace=$(cd -- "$workspace" && pwd -P)
  safe_path "$workspace" || { echo 'Niedozwolony znak w ścieżce.' >&2; exit 1; }
  extra=''
  if [[ "$kind" == codex ]]; then
    read -r -p 'UUID istniejącej sesji Codexa w tym katalogu: ' thread
    read -r -p "Port lokalnego App Servera [$((4500+count))]: " port
    port=${port:-$((4500+count))}
    [[ "$port" =~ ^[1-9][0-9]{0,4}$ && "$port" -le 65535 ]] || exit 1
    extra=", \"server\": \"127.0.0.1:$port\""
  else
    read -r -p 'UUID sesji Claude Code (Enter dla nowej): ' thread
    if [[ -z "$thread" ]]; then
      if [[ -r /proc/sys/kernel/random/uuid ]]; then
        thread=$(cat /proc/sys/kernel/random/uuid)
      else
        thread=$(uuidgen)
      fi
    fi
  fi
  if [[ ! "$thread" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]]; then
    echo 'Niepoprawny UUID.' >&2
    continue
  fi
  if grep -Fqi -e "\"name\": \"$name\"" -e "\"thread\": \"$thread\"" <<< "$rows"; then
    echo 'Imię i UUID muszą być unikalne.' >&2
    continue
  fi
  key="$tokens/$count.token"
  od -An -N32 -tx1 /dev/urandom | tr -d '[:space:]' > "$key"
  [[ -s "$key" ]] || exit 1
  if (( count )); then rows+=","$'\n'; fi
  rows+="  {\"name\": \"$name\", \"harness\": \"$kind\", \"model\": \"$model\", \"workspace\": \"$workspace\", \"thread\": \"$thread\", \"token_file\": \"$key\"$extra}"
  count=$((count+1))
done
if (( count==0 )); then rmdir "$tokens"; exit 1; fi
set -C
printf '[\n%s\n]\n' "$rows" > "$file"
printf 'Zapisano %s sesji. W każdym terminalu ustaw\nexport GG_HARNESSES_FILE=%q\n' "$count" "$file"
