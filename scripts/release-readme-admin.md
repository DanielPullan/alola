# Alola Admin

Alola Admin is an app for writing a website on your own computer and publishing it. It opens in your browser, and only you can
reach it there. It works with sites made with Pico CMS 2.x or with Alola, and can make a new one. Your web host only gets
the finished site.

It is an early version, so keep a copy of your site. The [guide](https://github.com/DanielPullan/alola/blob/main/docs/guide.md) says more.

## On a Mac

It needs macOS 11 or later, and a Mac with Apple's chip (M1 and later).

1. Drag **Alola Admin** into your folder Applications, and double-click it there.
2. The first time, macOS warns you that Apple can't check the app for malicious software, as it isn't signed with an Apple
   developer's certificate. Choose "Done", not "Move to Bin".
3. If you trust where it came from, open System Settings, then Privacy & Security, scroll down and choose "Open Anyway". The
   button is there for about an hour after you tried to open the app. macOS asks once more, and for your password.

From then on a double click is enough. Your browser opens with the app's page, and the app's boat is in the Dock. If you have closed the page,
click the boat to open it again. **To end the app,** choose "Quit Alola" in the menu at your site's
name, or click the boat with the right mouse button and choose "Quit".

macOS may ask whether the app can look into a folder, such as Documents. It needs that if your site is there. After an
update it may ask again.

## On Windows

`windows-x86_64` is for ordinary PCs, and `windows-arm64` for those with an ARM chip.

1. Click the zip with the right mouse button, choose "Extract All", and open the new folder.
2. Double-click **alola-admin**.
3. The first time, Windows may say "Windows protected your PC", as the program isn't signed. If you trust where it came from,
   choose "More info" and then "Run anyway".

A window with a few lines of text opens, and then your browser with the app's page. Leave that window open while you write: it is the
app. If you have closed the page, copy the address from the window into your browser. **To end the app,** choose
"Quit Alola" in the menu at your site's name, or close the window.

If Windows says that Smart App Control has blocked the app, there is no way to allow only this one. Don't turn off Smart App Control for
it.

## On Linux

To have it in the list of your apps, open a terminal in this folder and enter:

    mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
    cp alola-admin ~/.local/bin/
    cp alola-admin.desktop ~/.local/share/applications/
    cp alola-admin.png ~/.local/share/icons/hicolor/256x256/apps/

Then start **Alola Admin** from there. Or start it in the terminal with `./alola-admin`. A window with a few lines of text opens, and then
your browser with the app's page. Leave that window open while you write: it is the app. If you have closed the page, copy the address from the
window into your browser. **To end the app,** choose "Quit Alola" in the menu at your site's name, close the window, or press
Ctrl-C in it.

## A new version

When one is out, the app says so in a line of its page. Press "Update" there, and it puts the new one in its place and starts again. It
asks GitHub once a day, which you can switch off in its settings. `alola update` only updates `alola`.

You can also do it yourself: end the app, get the new archive from the [releases](https://github.com/DanielPullan/alola/releases), and
put the new app in the place of the old one. Your sites and the app's settings are elsewhere, so they stay.

## Licences

Alola Admin has the MIT licence, in [LICENSE](LICENSE). The notices of all the code by others in the program, the Rust
library's too, are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). Those two files must go with every copy of
the program. [COPYRIGHT-library.html](COPYRIGHT-library.html) is the Rust project's own longer list for its library.
On a Mac, all three are inside the app too.
