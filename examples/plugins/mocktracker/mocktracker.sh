#!/bin/sh
# The "tracker" is a folder: $MOCKTRACKER_DIR (default <home>/mocktracker) holds <id>.json, the
# items, and <id>.log, one line per event. Real plugins talk to a service instead.
set -eu
dir="${MOCKTRACKER_DIR:-$LOOPLESS_HOME/mocktracker}"
case "${1:-}" in
  source)
    # source get ID
    [ "${2:-}" = get ] && [ -f "$dir/${3:?item id}.json" ] || { echo "no item ${3:-}" >&2; exit 1; }
    cat "$dir/$3.json"
    ;;
  hook)
    # One event as one JSON line on stdin. Delivery is idempotent: the event id is the key.
    ev="$(cat)"
    field() { printf '%s' "$ev" | sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p" | head -n 1; }
    id="$(field event_id)"; kind="$(field kind)"; item="$(field item)"
    mkdir -p "$dir"
    grep -qs "^$id " "$dir/$item.log" 2>/dev/null || echo "$id $kind" >> "$dir/$item.log"
    ;;
  genfile)
    # A command of the plugin: genfile ID writes the item to stdout, like `source get`.
    exec sh "$0" source get "${2:?item id}"
    ;;
  *)
    echo "usage: mocktracker.sh source get ID | hook | genfile ID" >&2
    exit 2
    ;;
esac
