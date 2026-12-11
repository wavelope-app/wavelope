#!/bin/bash
# Unlocks the VM's screen: vm-e2e opens it in Terminal there when the screen is locked (a program
# started over SSH can't post events to the desktop session). It wakes the screen, types the VM's
# password (~/password) by key code, the U.S. layout's, then Return, with the project's helper
# (target/e2e/uihelper, which vm-e2e copies in first), and leaves its exit status in
# ~/e2e-unlock.status. Nothing of the password goes to a log or to the screen. (The macos-vm-e2e
# skill's kit: edit it there, never in a project's copy, and vendor it again.)
helper="$(cd "$(dirname "$0")/../../.." && pwd)/target/e2e/uihelper"
# The display on: asleep under the lock screen, it took the keys and showed nothing (the helper's
# events don't count as someone there).
caffeinate -u -t 2
/usr/bin/python3 - "$helper" <<'EOF'
import os, subprocess, sys, time

helper = sys.argv[1]
# Each character's key on the U.S. layout, and those typed with Shift.
plain = dict(zip("asdfhgzxcvbqweryt123465=97-80]ou[ip'lj;k\\,/nm.` ",
                 [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
                  24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 39, 37, 38, 41, 40, 42, 43, 44,
                  45, 46, 47, 50, 49]))
shifted = dict(zip("!@#$%^&*()_+{}|:\"<>?~", "1234567890-=[]\\;',./`"))
keys = []
for character in open(os.path.expanduser("~/password")).read().rstrip("\n"):
    if character in plain:
        keys.append([str(plain[character])])
    elif character.isupper() and character.lower() in plain:
        keys.append([str(plain[character.lower()]), "shift"])
    elif character in shifted:
        keys.append([str(plain[shifted[character]]), "shift"])
    else:
        print("the password has a character with no key on the U.S. layout")
        sys.exit(1)
# The helper logs what it posts only with UIHELPER_LOG set.
env = {name: value for name, value in os.environ.items() if name != "UIHELPER_LOG"}
# The lock screen ready for them: typed at once after it woke, the first keys were lost.
subprocess.run([helper, "move", "400", "300"], env=env, check=True)
time.sleep(2)
for key in keys:
    subprocess.run([helper, "key", *key], env=env, check=True)
    time.sleep(0.15)
subprocess.run([helper, "key", "36"], env=env, check=True)
EOF
echo $? >~/e2e-unlock.status
