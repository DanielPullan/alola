# Security

**Please don't report a security problem in a public issue.** Use GitHub's private reporting instead: on the page of this
repository, open "Security" and choose "Report a vulnerability". Say what happens, and how to make it happen.

Only the newest version gets fixes.

## Running `alola serve`

For a public site, plain files from `alola build` are the safer choice. `alola serve` has no HTTPS and no limits for slow or very
many visitors, so it always needs a web server in front that has both. The
[guide](docs/guide.md#running-a-site) has examples for nginx and Apache. What is wrong with a broken page is in the log, and not on the
page that visitors see.

These count as security problems: a request that gets a file which isn't meant to be sent, a page or template that reads
files outside of its site, and one that stops the whole server. So does a way to make `alola theme` or `alola update` write other files
than those they name, or get them from another place.
