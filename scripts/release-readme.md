# Alola

Alola turns a website made with Pico CMS 2.x into plain files that any web host can send, without PHP. It reads the same
folders, `content/`, `config/`, `themes/` and `assets/`, and makes the same pages from them. It is an independent project,
not made by, or connected with, the Pico CMS project.

It is an early version. Try it on your own computer first, and compare the pages with your old site.

## Use it

Put the program `alola` where you like. On Windows it is `alola.exe`, and "On Windows" below says how to start it. In the
folder where it is now:

    ./alola --version
    ./alola serve --root /path/to/your/site
    ./alola build --root /path/to/your/site --out /path/to/a/new/folder
    ./alola convert --root /path/to/your/site --out /path/to/another/new/folder

- `serve` shows the site at <http://127.0.0.1:8080/>. For a public site, plain files are the
  safer choice; `serve` always needs a web server in front.
- `build` writes the site as plain files. Read the notes that it prints before you put them online: all that is in that
  folder is public then.
- `convert` copies the site without Pico and PHP, to go on writing without them. Don't put that copy on a web host.
- `./alola --help` shows the rest.

The new folder can't be inside the site. Alola doesn't change the files of your site.

The programs for Linux and Windows need nothing else to be installed. For a public site, take Linux if you can. It is what we
test most.

To write in your browser instead of in files, there is an app, `alola-admin`:
<https://github.com/DanielPullan/alola/blob/main/docs/guide.md#writing-with-the-app>

## On a Mac

The program isn't signed with an Apple developer's certificate, and Apple hasn't checked it. If you got the archive with
a browser, macOS may refuse to start it, and say that "alola" was not opened because Apple could not verify that it is free
of malware. Don't move it to the Bin. If you trust where it came from and the checksum of the archive is right, try to
start it once, then choose "Open Anyway" under System Settings, Privacy & Security. Or take the mark of the download off
it, in the folder where the program is:

    xattr -d com.apple.quarantine alola

## On Windows

`windows-x86_64` is for ordinary PCs, and `windows-arm64` for those with an ARM chip. Unpack the zip first. Then open PowerShell
in the folder where the program is:

    .\alola.exe --version
    .\alola.exe serve --root "C:\Users\me\my site"
    .\alola.exe build --root "C:\Users\me\my site" --out "C:\Users\me\export"

Put paths with blanks in double quotes, without a `\` at the end. Ctrl-C stops `serve`. A double click on the program only
opens a window that closes again.

The program isn't signed. Windows may say "Windows protected your PC". If you trust where it came from and the checksum of
the archive is right, choose "More info" and then "Run anyway". This shows the checksum of the archive:

    Get-FileHash alola-*.zip

## Licences

Alola has the MIT licence, in [LICENSE](LICENSE). The notices of all the code by others in the program, the Rust
library's too, are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). Those two files must go with every copy of
the program. [COPYRIGHT-library.html](COPYRIGHT-library.html) is the Rust project's own longer list for its library.
