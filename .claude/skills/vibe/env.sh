# Source this at the start of every Bash call, from the root of the calyx-rust
# checkout: . .claude/skills/vibe/env.sh <project>
project=${1:?name the project folder}
export CALYX_VIBE_PROJECT=$project
libraries=$(rustc --print target-libdir)
command -v cygpath >/dev/null && libraries=$(cygpath "$libraries")
programs=${CARGO_TARGET_DIR:-$PWD/target}/release
command -v cygpath >/dev/null && programs=$(cygpath "$programs")
export PATH="$programs:$programs/deps:$libraries:$PATH"
export LD_LIBRARY_PATH="$programs/deps:$libraries:${LD_LIBRARY_PATH:-}"

# Runs calyx_gen on the project: gen <command> <asset file>...
gen() { local command=$1; shift; calyx_gen "$command" --project "$CALYX_VIBE_PROJECT" "$@"; }

# Sends a command to the project's headless editor and prints the answer.
ctl() { calyx_ctl --headless --project "$CALYX_VIBE_PROJECT" "$@"; }

# Starts the headless editor and waits until scenes can be loaded, which takes
# as long as the build of the project. Gives up after 30 minutes, or when the
# editor is gone.
editor() {
  ctl ping >/dev/null 2>&1 && { echo "a headless editor is open already" >&2; return 1; }
  ctl launch --release || return
  local info end=$((SECONDS + 1800))
  while info=$(ctl info) && ((SECONDS < end)); do
    grep -q '"assemblies_loaded": true' <<<"$info" && return
    sleep 2
  done
  echo "the project did not load. See the newest file in logs/" >&2
  ctl shutdown >/dev/null 2>&1
  return 1
}

# Prints the id of an asset for a component's field: asset_id room/lantern_mesh.meta
asset_id() { grep -oE '"id": *"[^"]+"' "$1" | head -1 | cut -d'"' -f4; }

# Creates an object, or keeps the one of that name, and sets one component on
# it. Fields that are left out get their defaults:
# give Lamp ComponentPointLight '{"intensity":4,"radius":6}'
give() {
  ctl object get "$1" >/dev/null 2>&1 || ctl object create "$1" >/dev/null || return
  ctl component get "$1" "$2" >/dev/null 2>&1 || ctl component add "$1" "$2" >/dev/null || return
  ctl component set "$1" "$2" "$3" >/dev/null
}

# Places a prefab, names it and prints its id: put <file.cxprefab> <name> x y z yaw
put() {
  local id
  id=$(ctl prefab instantiate "$1" --position "$3" "$4" "$5" --rotation 0 "$6" 0 |
    grep -m1 -oE '"id": *"[^"]+"' | cut -d'"' -f4)
  [ -n "$id" ] || return
  ctl component set "$id" ComponentID "{\"id\":\"$id\",\"name\":\"$2\",\"visible\":true}" >/dev/null &&
    echo "$id"
}

# Moves an object to x y z and turns its +Z towards the point tx ty tz, as a
# camera, a spot light or a stop of a camera path needs it:
# aim Eye 0 1.6 0  4 1 5
aim() {
  local turn
  turn=$(awk -v x="$2" -v y="$3" -v z="$4" -v a="$5" -v b="$6" -v c="$7" 'BEGIN {
    X = a - x; Y = b - y; Z = c - z; deg = 57.29578
    print -atan2(Y, sqrt(X * X + Z * Z)) * deg, atan2(X, Z) * deg, 0 }')
  ctl transform "$1" --world --position "$2" "$3" "$4" --rotation $turn >/dev/null
}

# Saves what the scene's camera sees: shot <file.png>
shot() { ctl screenshot --target game --size 1920x1080 --out "$1" >/dev/null; }

# Writes a material that shines and prints its id, for the flame of a lamp, a
# heater's coil or a dial: glow calyx_gen/<room>/flame 1.0 0.5 0.15 8
# The color goes from 0 to 1, and the strength comes last.
glow() {
  local file=$CALYX_VIBE_PROJECT/assets/$1 id
  id=$(printf %s "$1" | md5sum | sed -E 's/^(.{8})(.{4})(.{4})(.{4})(.{12}).*/\1-\2-\3-\4-\5/')
  cat > "$file.cxmat" <<END
{ "shader": "869cbd32-a789-f19d-3e24-5207f558d1c2", "variables": [
  { "group": 3, "binding": 2, "name": "emission_strength", "offset": 12, "span": 4, "value": { "Float": $5 } },
  { "group": 3, "binding": 2, "name": "emission_color", "offset": 16, "span": 16, "value": { "Color": [$2, $3, $4, 1.0] } }
] }
END
  cat > "$file.meta" <<END
{ "main": { "id": "$id", "name": "$1", "display_name": "${1##*/}",
  "type_uuid": "f98a7f41-84d4-482d-b7af-a670b07035ae" }, "inner": [] }
END
  echo "$id"
}

# Plays the open scene for one round of the camera's path and saves images at
# equal distances: flight <seconds of the round> <images> <path without ending>
flight() {
  local n frames
  frames=$(awk -v s="$1" -v n="$2" 'BEGIN { print int(s * 60 / n) }')
  ctl play >/dev/null || return
  ctl step --frames 2 >/dev/null
  for ((n = 1; n <= $2; n++)); do
    shot "$3-$n.png"
    ctl step --frames "$frames" >/dev/null
  done
  ctl stop >/dev/null
}
