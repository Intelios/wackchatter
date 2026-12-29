#!/bin/sh
# Only here for folders that hold WackChatter 3: its updater pulls `main`, and then runs this.
cat <<'WORDS'

WackChatter 4 is an app of its own, and doesn't start from this folder any more.
README.md says how to build it.

To go on with version 3:

    git switch 3.0-Legacy && ./start.sh

Your chats and characters are where they were.

WORDS
exit 1
