#!/bin/sh
# ./test.sh dorset: checks out/dorset.html and, if it is right, puts it here.
cd "$(dirname "$0")" && node tests/check.mjs "out/$1.html" "out/$1-points.bin" &&
./venv/bin/python -I tests/check.py "$1" && cp "out/$1.html" "$1.html.new" && mv "$1.html.new" "$1.html" && echo "$1.html is in place"
