# Security

**Please don't report a security problem in a public issue.** Use GitHub's private reporting instead: on the page of this
repository, open "Security" and choose "Report a vulnerability". Say what happens, and how to make it happen.

Only the newest version gets fixes.

## Running `alola serve`

Don't put `alola serve` straight on a public address. It has no HTTPS, it doesn't limit slow visitors or the number of
connections, and its error pages show the names of your files. If others are to reach it, put a proxy in front that does
HTTPS and sets such limits. Even then the error pages show those details.

These count as security problems: a request that gets a file which isn't meant to be sent, a page or template that reads
files outside of its site, and one that stops the whole server.
