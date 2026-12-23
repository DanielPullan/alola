---
Title: Backup nag
Description: A shell script that says nothing when the backups are fine and won’t stop when they aren’t.
Date: 2026-07-19
Template: sheet
part: SH-09
revision: D
status: In service
supply: cron
does: Complains about old backups
features:
    - Looks at the backup itself, not at the log of the program that made it
    - Silent when all is well
    - Fails if it can’t tell
    - Nineteen lines
limits:
    - [Age of newest backup, "0", "26", h]
    - [Size of newest backup, "50", "–", MB]
    - [Days I ignored it, "0", "3", d]
---
## Description

For two years I had a job that sent me a message each night: *Backup complete*. I stopped reading it after a week. When the disk was full, the message changed to
*Backup complete (0 files)*, and I stopped reading that, too.

This one is the other way round. It looks for a recent file that’s big enough. If there is one, it says nothing. If there isn’t, or if it can’t look, it says so and gives a status that isn’t 0.

## Code

~~~sh
#!/bin/sh
# Usage: backup-nag FOLDER
set -eu

folder=${1:?"which folder?"}
minutes=$((26 * 60))
kilobytes=$((50 * 1024))

if [ ! -d "$folder" ]; then
    echo "There is no $folder. Is the disk plugged in?" >&2
    exit 2
fi

good=$(find "$folder" -type f -name '*.tar.gz' \
    -mmin "-$minutes" -size "+${kilobytes}k")
if [ -z "$good" ]; then
    echo "No backup of a sensible size since yesterday in $folder" >&2
    exit 1
fi
~~~

Twenty-six hours, and not 24, as the backup takes longer some nights than others. With 24 it cried wolf every time I’d bought a new camera.

## Status

| Status | Meaning | What I do |
|---:|---|---|
| 0 | There’s a good one | Nothing. That’s the point |
| 1 | They’re too old or too small | Look at the disk |
| 2 | The folder isn’t there | Look *for* the disk |

## Still to do

It knows that there’s a file. It doesn’t know if the file can be opened. On the first of each month I restore one folder by hand and look at a photograph from it. It’s always the
same photograph, a wet dog, and I’m always pleased to see him.
