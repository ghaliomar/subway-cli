# Sourced by demo.tape, out of sight, before recording starts.
# It sets up a clean shell and defines `card` and `caption`.

# A throwaway config directory, so `subway fav` doesn't touch your favorites, and
# a short path for `subway fav add` to print.
rm -rf /tmp/subway-demo
export XDG_CONFIG_HOME=/tmp/subway-demo
export COLORTERM=truecolor
export LANG=en_US.UTF-8
export PS1='\[\e[1;38;2;63;185;80m\]❯\[\e[0m\] '
unset PROMPT_COMMAND
HISTFILE=/dev/null

# The follow scene replays three snapshots of the 1 to 7's feed recorded on December 19,
# 2026, from 4:28 to 4:30 AM (tests/fixtures/follow/1 to 3), so a train is seen moving
# along its line within seconds: a build with the test-hooks feature reads them instead
# of the network, one per refresh. `replay` makes `subway` that build, `live` undoes it.
cargo build --quiet --locked --features test-hooks || return
demo_bin="${CARGO_TARGET_DIR:-$PWD/target}/debug/subway"
for n in 1 2 3; do
  mkdir -p "/tmp/subway-demo/replay/$n"
  cp "tests/fixtures/follow/$n/gtfs.pb" "/tmp/subway-demo/replay/$n/"
done
printf '{"entity": []}' > /tmp/subway-demo/replay/1/alerts.json
replay() {
  subway() {
    SUBWAY_FIXTURES=/tmp/subway-demo/replay/1:/tmp/subway-demo/replay/2:/tmp/subway-demo/replay/3 \
      SUBWAY_NOW=1797672514,1797672544,1797672634 "$demo_bin" "$@"
  }
}
live() { unset -f subway; }

# A line badge in the official colors: badge <routes> <background r;g;b> <text r;g;b>
badge() {
  local route
  for route in $1; do
    printf '\e[1;48;2;%s;38;2;%sm %s \e[0m' "$2" "$3" "$route"
  done
}

# Prints its arguments centered in the terminal, ignoring color codes.
center() {
  local text="$*" plain width
  plain=$(printf '%s' "$text" | sed $'s/\e\\[[0-9;]*m//g')
  width=$(( ($(tput cols) - ${#plain}) / 2 ))
  printf '%*s%s\n' "$width" '' "$text"
}

# The title card, shown first and last so the GIF loops cleanly.
card() {
  local white='255;255;255' black='0;0;0'
  local strip white_bold=$'\e[1;38;2;240;246;252m' green=$'\e[1;38;2;63;185;80m' dim=$'\e[38;2;139;148;158m' off=$'\e[0m'
  strip="$(badge '1 2 3' '238;53;46' $white) $(badge '4 5 6' '0;147;60' $white)"
  strip+=" $(badge 7 '185;51;173' $white) $(badge 'A C E' '0;57;166' $white)"
  strip+=" $(badge 'B D F M' '255;99;25' $white) $(badge G '108;190;69' $white)"
  strip+=" $(badge 'J Z' '153;102;51' $white) $(badge L '167;169;172' $black)"
  strip+=" $(badge 'N Q R W' '252;204;10' $black) $(badge S '128;129;131' $white)"

  # The check mark is a Nerd Font icon, since Fira Code's own ✓ looks like a √.
  local check=$'\xef\x80\x8c'  # U+F00C, in UTF-8 for macOS's bash 3.2

  tput civis
  clear
  printf '\n%.0s' $(seq $(( ($(tput lines) - 19) / 2 )))
  center "$strip"
  echo
  echo
  center "${white_bold}█▀▀▀▀ █   █ █▀▀▀▄ █   █ █▀▀▀█ █   █${off}"
  center "${white_bold}▀▀▀▀█ █   █ █▀▀▀▄ █ █ █ █▀▀▀█ ▀▀█▀▀${off}"
  center "${white_bold}▀▀▀▀▀ ▀▀▀▀▀ ▀▀▀▀   ▀ ▀  ▀   ▀   ▀  ${off}"
  echo
  center "NYC Subway arrivals and service alerts in your terminal"
  echo
  echo
  center "${green}╭──────────────────────────────────────────────────────────╮${off}"
  center "${green}│${off}  ${green}${check}${off} ${white_bold}Works out of the box: no API keys or accounts needed${off}  ${green}│${off}"
  center "${green}╰──────────────────────────────────────────────────────────╯${off}"
  echo
  echo
  center "${dim}brew install ghaliomar/tap/subway-cli  ·  macOS, Linux and Windows${off}"

  # Wait for Enter (pressed out of sight) so no prompt or cursor shows under the card.
  read -rs
  tput cnorm
}

# Clears the screen and prints a comment describing the next step.
caption() {
  clear
  printf '\e[38;2;139;148;158m# %s\e[0m\n' "$*"
}

clear
