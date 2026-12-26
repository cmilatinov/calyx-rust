# Source this at the start of every Bash call, from the root of the calyx-rust
# checkout: . .claude/skills/vibe/env.sh <project>
project=${1:?name the project folder}
export CALYX_VIBE_PROJECT=$project
libraries=$(rustc --print target-libdir)
command -v cygpath >/dev/null && libraries=$(cygpath "$libraries")
export PATH="$PWD/target/release:$PWD/target/release/deps:$libraries:$PATH"
export LD_LIBRARY_PATH="$libraries:${LD_LIBRARY_PATH:-}"

# Runs calyx_gen on the project: gen <command> <asset file>...
gen() { local command=$1; shift; calyx_gen "$command" --project "$CALYX_VIBE_PROJECT" "$@"; }

# Sends a command to the project's headless editor and prints the answer.
ctl() { calyx_ctl --headless --project "$CALYX_VIBE_PROJECT" "$@"; }

# Starts the headless editor and waits until scenes can be loaded.
editor() {
  ctl ping >/dev/null 2>&1 && { echo "a headless editor is open already" >&2; return 1; }
  ctl launch --release && until ctl info | grep -q '"assemblies_loaded": true'; do sleep 2; done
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
