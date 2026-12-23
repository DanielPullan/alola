# The web page of Alola

A page that turns a Pico CMS site into plain files, in the visitor's own browser. Nothing is sent anywhere. It is an
independent project, not made by, or connected with, the Pico CMS project.

## Host it

Put `index.html` on any static host. That is the whole page, and it needs no other file.

- `_headers` has headers for Cloudflare Pages and Netlify. Put it beside `index.html`.
- `nginx.conf` has the same for nginx. It goes inside the server block, and expects the page in `/var/www/alola`.

The headers also stop others from showing the page in a frame. The policy in them names the script by its hash, so take
the new headers with each new page.

The host mustn't change the file. Switch off analytics, "Rocket Loader", minifying and the like: the browser would refuse
the scripts that they add.

## Check it

To see that nothing is sent, load the page, go offline and drop your site on it. Close the tab before you go online again.

Everything in the zip that the page saves will be public once you put it online. Read its list of files first.

## Licences

Alola has the MIT licence, in [LICENSE](LICENSE). The notices of all the code by others in the page, the Rust library's
too, are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). The page has both in itself and shows them under
"Licences", so whoever gets `index.html` gets them. [COPYRIGHT-library.html](COPYRIGHT-library.html) is the Rust
project's own longer list for its library.
