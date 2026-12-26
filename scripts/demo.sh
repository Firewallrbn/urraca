#!/usr/bin/env bash
# Makes the pictures of the README from a demo library, apart from the real one. Its interfaces are
# the pages in docs/demo, of products that do not exist.
#   scripts/demo.sh [folder]     where to leave the pictures (docs/img)
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$root/docs/img}"
chrome="${UIPLACE_BROWSER:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
tmp="$(mktemp -d)"
export UIPLACE_HOME="$tmp/library"
port=8931
(cd "$root" && cargo build -p place-cli && cargo build -p place-app --features demo)
bin="${CARGO_TARGET_DIR:-$root/target}/debug"
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/docs/demo" >/dev/null 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null; rm -rf "$tmp"' EXIT
sleep 1

# name, then what an agent would write about it
site() { local name="$1"; shift; "$bin/uiplace" add "http://127.0.0.1:$port/$name.html" "$@" >/dev/null; }
picture() {
  local name="$1" size="$2"; shift 2
  "$chrome" --headless=new --user-data-dir="$tmp/$name" --hide-scrollbars --force-device-scale-factor=2 \
    --window-size="$size" --screenshot="$tmp/$name.png" "http://127.0.0.1:$port/$name.html" >/dev/null 2>&1
  "$bin/uiplace" add "$tmp/$name.png" --url "https://$name.example" "$@" >/dev/null
}

site barro --style minimal,playful --type e-commerce --component "cards,navbar" --tag "ceramics,warm" --collection Shops & a=$!
site bloque --style brutalist --type "landing page" --component "hero,schedule" --tag "event,typography" --collection "Big type" & b=$!
site tally --style minimal --type pricing --component "cards,navbar" --tag "saas,finance" & c=$!
wait "$a"; wait "$b"; wait "$c"
picture cinta 1000,1000 --title "Cinta: a tape player" --style "retro,playful" --type "mobile app" --component player --tag music
site norte --style monochrome,minimal --type "landing page" --component "command palette,hero" --tag "developer tools" & a=$!
picture paso 1200,900 --title "Paso: onboarding for a walking app" --style playful --type "onboarding,mobile app" --component illustration --tag health
wait "$a"
picture nimbo 960,1200 --title "Nimbo: weather through glass" --style "glass,gradient" --type "mobile app" --component "cards,forecast" --tag weather --collection Glass
site olivar --style editorial --type "landing page" --component "hero,illustration" --tag "food,serif" --collection "Big type"
site pulse --style neon --type dashboard --component "charts,sidebar,cards" --tag "analytics,finance" \
  --notes "The glow only appears on the data, never on the controls."
sqlite3 "$UIPLACE_HOME/library.sqlite" \
  "UPDATE items SET url='https://'||substr(url,instr(url,'$port/')+5,instr(url,'.html')-instr(url,'$port/')-5)||'.example' WHERE url LIKE '%127.0.0.1%';
   UPDATE items SET source=rtrim(substr(url,9),'/'), favorite=(title LIKE 'Pulse%' OR title LIKE 'Nimbo%');"
"$bin/uiplace" list | cat

mkdir -p "$out"
UIPLACE_DEMO="$tmp/pictures" "$bin/ui-place"
cp "$tmp/pictures/1-grid.png" "$out/grid.png"
cp "$tmp/pictures/4-website.png" "$out/website.png"
