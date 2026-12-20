# The macos-vm-e2e skill's kit: the end-to-end test's machinery, for a project's script/e2e/run to
# source. Edit it in the skill, never in a project's copy (script/e2e/kit/), and vendor it again.
#
# A project's script/e2e/run, from its root:
#
#   source script/e2e/config.sh      # app_name, project, app_bundle, build_command, log_prefix
#   source script/e2e/kit/e2e.sh
#   scenarios=(launch editor ...)    # every scenario, in the order they run
#   db_name=journal.sqlite           # the scenario's database, in its folder ($db)
#   start_app() {                    # the app, on $db, its log lines under $log_prefix: exec it
#     exec env SELF_DEBUG=1 SELF_TICKS="$ticks" "$app" --db "$db" "$@"
#   }
#   scenario_start() { ...; }        # optional: after the app's window is up (wait for it to load)
#   after_scenario() { ...; }        # optional: after its app is closed (quit what it opened)
#   after_run() { ...; }             # optional: in cleanup, once at the end
#   scenario_editor() { step "..."; key $KEY_N cmd; check "..." log_has "opened ..."; }
#   e2e_run "$@"
#
# e2e_run takes [--no-build] [--record] [--load N] [scenario...] and --list. Each scenario runs on
# a new database, in a folder of its own (target/e2e/<run>/01-launch/), the app launched on it, in
# a subshell: its first failed check ends it (a screenshot, failed-<name>.png, and the end of its
# app log say where it was), and the next one starts. Named, only those run. Output goes to
# target/e2e/<timestamp>/: results.txt (a line for each check), inputs.txt (what was posted again
# and what was lost, and where: kit/inputs), the logs of each event's way (input.log,
# session.log), screenshots, and with --record a screen recording.

KIT_VERSION=2
kit=script/e2e/kit

# MARK: Checks

# step <name>: a heading for the checks that follow.
step() {
  printf '\n▸ %s\n' "$*"
  echo "$(date +%s) step $* (load $(sysctl -n vm.loadavg | cut -d' ' -f2))" >>"$UIHELPER_LOG"
}
# check <description> <command...>: passes when the command does.
check() {
  local description=$1
  shift
  if "$@"; then
    printf '  ✓ %s\n' "$description"
    echo "✓ ${scenario:-run} $description" >>"$results"
  else
    fail "$description"
  fi
}
# fail <description>: a check that failed. In a scenario, that's its end: a screenshot of the
# window and the end of its app log (the input lines and $log_noise left out) say where it was.
fail() {
  printf '  ✗ %s\n' "$1"
  echo "✗ ${scenario:-run} $1" >>"$results"
  [[ -n "${scenario:-}" ]] || return 1
  [[ -z "${WX:-}" ]] || screencapture -x -R"$WX,$WY,$WW,$WH" "$out/failed-$scenario.png"
  printf '    the end of its app log:\n'
  grep -vF -- "$log_prefix input " "$log" | grep -vE -- "${log_noise:-^$}" | tail -12 |
    sed 's/^/      /'
  exit 1
}
equals() { [[ "$1" == "$2" ]] || { printf '    expected %q, got %q\n' "$2" "$1"; return 1; }; }
# wait_for <seconds> <command...>: until the command passes, at least that long. SECONDS counts
# whole seconds, so `>=` would give up after as little as one second less (a 3-second countdown
# missed by `wait_for 5`).
wait_for() {
  local deadline=$((SECONDS + $1))
  shift
  until "$@"; do
    ((SECONDS > deadline)) && return 1
    sleep 0.1
  done
}
log_has() { grep -qF -- "$1" "$log"; }
log_count() { grep -cF -- "$1" "$log"; }
log_count_is() { [[ "$(log_count "$1")" -eq "$2" ]]; } # log_count_is <text> <times>
log_mark() { log_start=$(($(wc -l <"$log") + 1)); }   # log_since looks only at lines after this
# log_since reads to the end (no -q): grep stopping at the match left tail writing into a closed
# pipe, and its SIGPIPE failed the check under pipefail, with 16 KB or more after the match.
log_since() { tail -n "+$log_start" "$log" | grep -F -- "$1" >/dev/null; }
sql() { sqlite3 "$db" "$1"; }
windows_are() { [[ "$("$helper" count "$app_pid")" == "$1" ]]; } # windows_are <count>
keyboard_is() { [[ "$("$helper" keyboard | cut -d' ' -f2)" == "$1" ]]; } # keyboard_is en|sk
now() { perl -MTime::HiRes=time -e 'printf "%.3f", time'; }
window_found() { "$helper" window "$app_pid" >/dev/null 2>&1; }
app_exited() { ! kill -0 "$app_pid" 2>/dev/null; }
# app_in_front: the app is the active one, the one keys go to. A system dialog it asked for (a
# password) is another process's, which has them once it's ready: wait for `! app_in_front` before
# typing into it (`drive session type`).
app_in_front() {
  [[ "$(lsappinfo info -only pid "$(lsappinfo front)" | grep -oE '"?pid"? ?= ?[0-9]+' |
    grep -oE '[0-9]+' | head -1)" == "$app_pid" ]]
}
not_app_in_front() { ! app_in_front; }

# MARK: Input

# drive <command> [args...]: an input (key, type, click, rightclick, sidebutton, move, drag,
# scroll), posted by the driver, which answers once it's arrived in the app. It says so here when
# an event had to be posted again, or never arrived (and why: the app stopped ticking, something
# else has the keyboard), and fails. `drive session <command>` is for another process's window (a
# system dialog): posted once at a hand's pace, nothing seeing it arrive (a password field's secure
# input hides keys even from the session tap), the keyboard not checked, what's typed kept out of
# the logs. Wait for the dialog to have the keyboard first (`wait_for 10 not_app_in_front`).
drive() {
  local reply again shown="$*"
  [[ "$1 ${2:-}" != "session type" ]] || shown="session type (${#3} characters)"
  # A write to a driver that's gone would end this script (SIGPIPE).
  kill -0 "${driver_pid:-0}" 2>/dev/null && printf '%s\n' "$*" >&3 && IFS= read -r reply <&4 ||
    { printf '    (%s: the driver is gone)\n' "$shown"; return 1; }
  case $reply in
  "ok 0 "*) ;;
  ok\ *)
    again=${reply#ok }
    printf '    (%s: %s sent again)\n' "$shown" "${again%% *}"
    ;;
  *)
    printf '    (%s: %s)\n' "$shown" "${reply#fail }"
    return 1
    ;;
  esac
}
key() { drive key "$@"; } # key <code> [cmd|shift|alt|ctrl]...
type_text() { drive type "$1"; }
# Points are in the window, in points; the helper takes them on the screen.
# click <x> <y> [2]: a click (or a double-click) at a point in the window.
click() { drive click "$((WX + $1))" "$((WY + $2))" ${3:+"$3"}; }
right_click() { drive rightclick "$((WX + $1))" "$((WY + $2))"; }
# side_button back|forward <x> <y>: the mouse's back or forward side button (buttons 4 and 5),
# pressed at a point in the window.
side_button() { drive sidebutton "$1" "$((WX + $2))" "$((WY + $3))"; }
# move_to <x> <y>...: the mouse moved through points in the window.
move_to() {
  local -a screen=()
  while (($#)); do screen+=("$((WX + $1))" "$((WY + $2))") && shift 2; done
  drive move "${screen[@]}"
}
# drag <x> <y> <x> <y>...: pressed at the first point in the window, dragged through the rest,
# let go at the last.
drag() {
  local -a screen=()
  while (($#)); do screen+=("$((WX + $1))" "$((WY + $2))") && shift 2; done
  drive drag "${screen[@]}"
}
# scroll <pixels> [times] [ms between]: scroll-wheel events where the mouse is; negative scrolls
# down.
scroll() { drive scroll "$@"; }

# Virtual key codes (the U.S. layout's places: a layout that types other characters there, Slovak
# QWERTZ, say, has other characters under the same codes).
KEY_A=0 KEY_S=1 KEY_D=2 KEY_F=3 KEY_H=4 KEY_G=5 KEY_Z=6 KEY_X=7 KEY_C=8 KEY_V=9 KEY_B=11 KEY_Q=12
KEY_W=13 KEY_E=14 KEY_R=15 KEY_Y=16 KEY_T=17 KEY_1=18 KEY_2=19 KEY_3=20 KEY_4=21 KEY_6=22 KEY_5=23
KEY_EQUAL=24 KEY_9=25 KEY_7=26 KEY_MINUS=27 KEY_8=28 KEY_0=29 KEY_RIGHT_BRACKET=30 KEY_O=31
KEY_U=32 KEY_LEFT_BRACKET=33 KEY_I=34 KEY_P=35 KEY_RETURN=36 KEY_L=37 KEY_J=38 KEY_QUOTE=39
KEY_K=40 KEY_SEMICOLON=41 KEY_BACKSLASH=42 KEY_COMMA=43 KEY_SLASH=44 KEY_N=45 KEY_M=46
KEY_PERIOD=47 KEY_TAB=48 KEY_SPACE=49 KEY_GRAVE=50 KEY_BACKSPACE=51 KEY_ESCAPE=53
KEY_FORWARD_DELETE=117 KEY_HOME=115 KEY_END=119 KEY_PAGE_UP=116 KEY_PAGE_DOWN=121
KEY_LEFT=123 KEY_RIGHT=124 KEY_DOWN=125 KEY_UP=126

# MARK: The window

# shot <name>: the window, as <name>.png; with --record, shots.txt says when, in seconds into the
# recording (about: ffmpeg takes a moment to start), to find what led up to it there.
shot() {
  [[ -n "${recording_started:-}" ]] &&
    echo "$1 $(perl -MTime::HiRes=time -e "printf '%.2f', time - $recording_started")" >>"$out/shots.txt"
  screencapture -x -R"$WX,$WY,$WW,$WH" "$out/$1.png"
}
# shot_front <name>: the app's window in front (another than the main one), as <name>.png.
shot_front() {
  local bounds fx fy fw fh
  bounds=$("$helper" window "$app_pid" front) || bounds="$WX $WY $WW $WH"
  read -r fx fy fw fh <<<"$bounds"
  screencapture -x -R"$fx,$fy,$fw,$fh" "$out/$1.png"
}
# shot_screen <name>: the whole screen (a system dialog over the app).
shot_screen() { screencapture -x "$out/$1.png"; }

# launch [args...]: the app (start_app) on the scenario's database, its window found and clicked
# at $activate_at (empty toolbar, to make it active). launched_in says how long that took, and
# window_in how long its window took to show. A window that hasn't shown after 15 s is noted, with
# what macOS made of it then (stuck-launch-N.txt: `sample` of its threads, then `lsappinfo` and the
# windows on screen); after 40 s, the app is launched once more. (In the VM, with the screen
# recorded, launches grew slower through a run, from 5 s to 26 s, and a few showed no window for
# longer: the memory ran short.)
launch() {
  local started try stuck
  started=$(now)
  for try in 1 2; do
    start_app "$@" >>"$log" 2>&1 &
    app_pid=$!
    echo "$app_pid" >"$dir/app.pid"
    drive app "$app_pid" "$log"
    wait_for 15 window_found && break
    stuck="$dir/stuck-launch-$try.txt"
    sample "$app_pid" 2 -file "$stuck" >/dev/null 2>&1
    { printf '\n\nlsappinfo:\n' && lsappinfo list && printf '\nwindows:\n' && "$helper" windows; } \
      >>"$stuck" 2>&1
    if wait_for 25 window_found; then
      printf '    (its window after %s s: %s)\n' "$(perl -e "printf '%.0f', $(now) - $started")" \
        "${stuck#"$out"/}" | tee -a "$out/notes.txt"
      break
    fi
    ((try == 2)) && fail "its window appears"
    kill -9 "$app_pid" 2>/dev/null
    printf '    (no window after 40 s: launched again; %s)\n' "${stuck#"$out"/}" |
      tee -a "$out/notes.txt"
  done
  window_in=$(perl -e "printf '%.1f', $(now) - $started")
  sleep 0.8 # a window zooms in as it opens, and its bounds are a few px off until that's done
  read -r WX WY WW WH <<<"$("$helper" window "$app_pid")"
  click "${activate_at[@]}"
  sleep 0.3
  launched_in=$(perl -e "printf '%.1f', $(now) - $started")
}
activate_at=(140 28)

# MARK: Recording

start_recording() {
  [[ -n "$record" ]] || return 0
  local device
  device=$(ffmpeg -hide_banner -f avfoundation -list_devices true -i "" 2>&1 |
    sed -n 's/.*\[\([0-9]*\)\] Capture screen 0.*/\1/p')
  ffmpeg -hide_banner -loglevel error -f avfoundation -capture_cursor 1 -capture_mouse_clicks 1 \
    -framerate 15 -i "${device}:none" \
    -vf "scale=trunc(iw*3/8)*2:-2" \
    -c:v libx264 -preset ultrafast -crf 23 -pix_fmt yuv420p -movflags +faststart \
    "$out/recording.mp4" </dev/null >"$out/ffmpeg.log" 2>&1 &
  recorder_pid=$!
  recording_started=$(now)
  sleep 1.5
}
stop_recording() {
  [[ -n "$record" ]] || return 0
  kill -INT "$recorder_pid" 2>/dev/null
  wait "$recorder_pid" 2>/dev/null
}

# MARK: The driver

# The driver, for the whole run (`uihelper serve`): commands to it on fd 3, its answers on fd 4
# (FIFOs: the VM's bash is 3.2, with no coprocesses to speak of). It also logs each event that
# gets through the HID system, with its tag (session.log).
start_driver() {
  local reply
  mkfifo "$out/driver.in" "$out/driver.out"
  "$helper" serve "$log_prefix" "$out/ticks.log" "$out/session.log" \
    <"$out/driver.in" >"$out/driver.out" 2>>"$out/driver.log" &
  driver_pid=$!
  exec 3>"$out/driver.in" 4<"$out/driver.out"
  printf 'hello %s\n' "$KIT_VERSION" >&3 && IFS= read -r reply <&4
  [[ "$reply" == "ok $KIT_VERSION" ]] ||
    { echo "the driver: ${reply:-no answer: $(tail -1 "$out/driver.log")}" >&2 && exit 2; }
}
# stop_driver: the driver told it's the end (it writes its totals) and gone.
stop_driver() {
  [[ -n "${driver_pid:-}" ]] || return 0
  exec 3>&-
  wait "$driver_pid" 2>/dev/null
  exec 4<&-
  driver_pid=
}

# MARK: Scenarios

# run_scenario <number> <name>: a new database and app log in a folder of their own, the app
# launched on them, then the scenario, in a subshell: a failed check ends it there (fail). Then the
# app is closed, and what it left (close_app).
run_scenario() {
  local status
  scenario=$2
  dir="$out/$(printf '%02d' "$1")-$scenario"
  db="$dir/$db_name" log="$dir/app.log"
  mkdir -p "$dir"
  : >"$log"
  printf '\n━━ %s (%s)\n' "$scenario" "$(vm_state)"
  echo "$(date +%s) scenario $scenario ($(vm_state))" >>"$UIHELPER_LOG"
  "$helper" keyboard com.apple.keylayout.US >/dev/null 2>&1
  (
    log_mark
    launch
    ! declare -F scenario_start >/dev/null || scenario_start
    printf '  (launched in %s s, its window in %s)\n' "$launched_in" "$window_in"
    "scenario_${scenario//-/_}"
  )
  status=$?
  # Ended other than by a check (a command that failed under set -u, say): that's a failure too.
  ((status == 0)) || grep -q "^✗ $scenario " "$results" 2>/dev/null ||
    echo "✗ $scenario ended early (status $status)" | tee -a "$results"
  close_app
  scenario=
}
# vm_state: what the machine is like as a scenario starts: its load, swap and free memory, and the
# processes holding the most.
vm_state() {
  printf 'load %s, swap %s, %s MB free; %s' \
    "$(sysctl -n vm.loadavg | cut -d' ' -f2)" "$(sysctl -n vm.swapusage | awk '{print $6}')" \
    "$(vm_stat | awk '/Pages free/ {gsub(/\./, "", $3); print int($3 * 16384 / 1048576)}')" \
    "$(ps -axo rss=,comm= | sort -rn | head -3 |
      awk '{n = split($2, path, "/"); printf "%s%s %d MB", sep, path[n], $1 / 1024; sep = ", "}')"
}
# close_app: the scenario's app gone (killed if it's still running), then after_scenario; no key
# left held.
close_app() {
  local pid
  pid=$(cat "$dir/app.pid" 2>/dev/null)
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
    kill "$pid"
    wait_for 5 bash -c "! kill -0 $pid 2>/dev/null" || kill -9 "$pid"
  fi
  ! declare -F after_scenario >/dev/null || after_scenario
  drive release >/dev/null
}

e2e_cleanup() {
  [[ -n "${recorder_pid:-}" ]] && kill -INT "$recorder_pid" 2>/dev/null
  # The app of a scenario cut short (each scenario's runs in a subshell of its own).
  [[ -f "${dir:-}/app.pid" ]] && kill "$(cat "$dir/app.pid")" 2>/dev/null
  ! declare -F after_run >/dev/null || after_run
  stop_driver
  "$helper" release 2>/dev/null
  [[ -n "${loaders[*]:-}" ]] && kill ${loaders[*]} 2>/dev/null
  [[ -n "${keyboard_at_start:-}" ]] && "$helper" keyboard "$keyboard_at_start" 2>/dev/null
  # Launching the build registers it with Launch Services; only the installed app should be.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
    -u "$root/$app_bundle" >/dev/null 2>&1
}

# MARK: Run

# e2e_run [--no-build] [--record] [--load N] [scenario...] | --list
e2e_run() {
  local build=1 number name passed failed i
  local -a chosen=()
  record= load=0
  while (($#)); do
    case $1 in
    --no-build) build= ;;
    --record) record=1 ;;
    --load) load=$2 && shift ;;
    --list) printf '%s\n' "${scenarios[@]}" && exit 0 ;;
    -*) echo "unknown option $1" >&2 && exit 2 ;;
    *)
      [[ " ${scenarios[*]} " == *" $1 "* ]] || { echo "no scenario $1 (--list names them)" >&2 && exit 2; }
      chosen+=("$1")
      ;;
    esac
    shift
  done
  [[ -n "${chosen[*]:-}" ]] || chosen=("${scenarios[@]}")
  root=$(pwd)
  [[ -z "$build" ]] || $build_command >/dev/null
  app="$root/$app_bundle/Contents/MacOS/$app_name"
  helper="$root/target/e2e/uihelper"
  mkdir -p target/e2e
  # script/vm/e2e builds it on the Mac and copies it in, as it does the app: compiling it in the
  # VM took a core for seconds as the run started. Built again whenever its source isn't the one
  # it was built from (uihelper.source).
  local source_hash
  source_hash=$(shasum -a 256 "$kit/uihelper.swift" | cut -c1-16)
  if [[ ! -x "$helper" || "$(cat "$helper.source" 2>/dev/null)" != "$source_hash" ]]; then
    swiftc -O "$kit/uihelper.swift" -o "$helper" && echo "$source_hash" >"$helper.source"
  fi
  # Apps switch the keyboard (to what's written's language, say); cleanup puts back the one there
  # was, and each scenario starts on U.S.
  keyboard_at_start=$("$helper" keyboard | cut -d' ' -f1)

  out="$root/target/e2e/$(date +%Y%m%d-%H%M%S)"
  mkdir -p "$out"
  ticks="$out/ticks.log"
  # What the driver posts, with each event's tag (uihelper.swift), and the steps between.
  export UIHELPER_LOG="$out/input.log"
  echo "$(date +%s) - options: build=$build record=$record load=$load" >>"$UIHELPER_LOG"
  # A line for each check: ✓ or ✗, the scenario, what it checked.
  results="$out/results.txt"
  : >"$results"
  trap e2e_cleanup EXIT
  start_driver
  # More load: busy loops, one a core.
  loaders=()
  for ((i = 0; i < load; i++)); do
    (while :; do :; done) &
    loaders+=($!)
  done

  start_recording
  for ((number = 1; number <= ${#chosen[@]}; number++)); do
    run_scenario "$number" "${chosen[number - 1]}"
  done
  stop_recording
  [[ -z "$record" ]] || check "the screen recording is a playable video" \
    bash -c "ffprobe -v error -show_entries format=duration -of csv=p=0 '$out/recording.mp4' | grep -Eq '^[1-9][0-9]+\.'"
  stop_driver

  printf '\n'
  "$kit/inputs" --prefix "$log_prefix" "$out" | tee "$out/inputs.txt"
  # Each scenario's checks passed, and where it stopped.
  printf '\n'
  for name in "${chosen[@]}"; do
    printf '  %-12s %3d passed' "$name" "$(grep -c "^✓ $name " "$results")"
    grep "^✗ $name " "$results" | head -1 | sed "s/^✗ $name /, then ✗ /" | tr -d '\n'
    printf '\n'
  done
  [[ ! -s "$out/notes.txt" ]] || { printf '\n' && sed 's/^ *//' "$out/notes.txt"; }
  passed=$(grep -c '^✓' "$results") failed=$(grep -c '^✗' "$results")
  printf '\n%d passed, %d failed\nScreenshots and logs: %s\n' "$passed" "$failed" "$out"
  ((failed == 0))
}
