//! What the server makes of the lines that sites have in their `.htaccess`.

use super::*;

const PICO_RULES: &str = "<IfModule mod_rewrite.c>
    RewriteEngine On
    #RewriteBase /

    # May be required to access sub directories
    RewriteRule ^(config|content|content-sample|lib|vendor)(/|$) index.php [L]
    RewriteRule ^(CHANGELOG\\.md|composer\\.(json|lock|phar))(/|$) index.php [L]
    RewriteRule (^\\.|/\\.)(?!well-known(/|$)) index.php [L]

    RewriteCond %{REQUEST_FILENAME} !-f
    RewriteCond %{REQUEST_FILENAME} !-d
    RewriteRule ^ index.php [L]

    <IfModule mod_env.c>
        SetEnv PICO_URL_REWRITING 1
    </IfModule>
</IfModule>

Options -Indexes -MultiViews
";

/// The site's folder with this `.htaccess`.
fn top(rules: &str) -> (tempfile::TempDir, Top) {
    let dir = tempfile::tempdir().unwrap();
    for name in ["members/linked.jpg", "images/a.jpg"] {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }
    fs::write(dir.path().join(".htaccess"), rules).unwrap();
    let top = Top::of(dir.path());
    (dir, top)
}

/// What these rules, with those of Pico, say about a file.
fn access(rules: &str, file: &str) -> Access {
    let (_dir, top) = top(rules);
    let found = top.file(file).access;
    match top.unclear.is_empty() {
        true => found,
        false => found.max(Access::Unclear),
    }
}

fn members(rules: &str) -> Access {
    access(&format!("{PICO_RULES}\n{rules}\n"), "members/linked.jpg")
}

#[test]
fn folders_that_their_htaccess_closes_stay_closed() {
    let closed = [
        "Deny from all",
        "deny from all",
        "Order allow,deny",
        "Require all denied",
        "Require valid-user",
        "Require ip 10.0.0.1",
        "AuthType Basic",
        "<IfModule mod_authz_core.c>\n  Require \\\n all denied\n</IfModule>",
        "<Files \"*.png\">\nRequire all denied\n</Files>",
        // What one file is allowed doesn't count for the others.
        "Order allow,deny\n<Files \"logo.png\">\nAllow from all\n</Files>",
        "Order allow,deny\n<IfModule a.c>\n<Files b>\nAllow from all\n</Files>\n</IfModule>",
        "RewriteEngine On\nRewriteRule .* - [F]",
        "SomethingNew yes",
        "SetEnvIf Referer x ok\nOrder deny,allow\nDeny from all\nAllow from env=ok",
        "SetEnvIf Referer x ok\nOrder allow,deny\nAllow from env=ok",
        "SetEnvIfNoCase User-Agent x bad\nAllow from all\nDeny from env=bad",
        "SetEnvIf Referer x ok\nRequire env ok",
        "<If \"true\">\n</If>",
    ];
    let open = [
        "",
        "# Deny from all",
        "Options -Indexes",
        "Require all granted",
        "Order allow,deny\nAllow from all",
        "<IfModule mod_expires.c>\nExpiresActive On\nExpiresDefault \"access plus 1 week\"\n</IfModule>",
        "php_flag engine off",
        "SetEnvIf Origin x cors\nRequestHeader unset Proxy\nSetOutputFilter DEFLATE\nCharsetDefault utf-8",
        "<Files logo.png>\nOrder allow,deny\n</Files>\nAllow from all",
        "<IfModule !mod_authz_core.c>\nOrder allow,deny\nAllow from all\n</IfModule>",
        // The usual lines against scripts in a folder for pictures.
        "<FilesMatch \"\\.(?i:php|php\\d|phtml)$\">\nRequire all denied\n</FilesMatch>",
        "<Files *.php>\nDeny from all\n</Files>\nRemoveHandler .php\nSetHandler none",
    ];
    let folder = |rules: &str| Rules::new(&directives(rules)).file("a.png");
    for rules in closed {
        assert_ne!(folder(rules), Access::Open, "{rules}");
    }
    for rules in open {
        assert_eq!(folder(rules), Access::Open, "{rules}");
    }
}

/// Each rule, and which files it closes.
#[test]
fn rules_for_some_files_close_only_those() {
    let all = [
        "a.css",
        "a.csv",
        "a.js",
        "b.JS",
        "c.csv",
        "logo.png",
        "logo2.png",
    ];
    let csv = &["a.csv", "c.csv"][..];
    let everything = &all[..];
    for (rule, closed) in [
        ("<Files *.twig>", &[][..]),
        ("<FilesMatch \"^\\.\">", &[]),
        ("<Files \"*.psd\">", &[]),
        ("<FilesMatch \"\\.(htaccess|ini|log|sh|bak)$\">", &[]),
        ("<FilesMatch \"^.*\\.(ini|csv)$\">", csv),
        ("<FilesMatch \"(?i)\\.CSV$\">", csv),
        ("<Files ~ \"\\.c(sv|ab)$\">", csv),
        ("<FilesMatch \"^\\.|\\.csv$\">", csv),
        ("<Files ?.csv>", csv),
        ("<FilesMatch \"\\.js$\">", &["a.js", "b.JS"]),
        ("<Files logo.png>", &["logo.png"]),
        (
            "<FilesMatch \"^logo[0-9]*\\.png$\">",
            &["logo.png", "logo2.png"],
        ),
        ("<FilesMatch \"^logo\\d+\\.\">", &["logo2.png"]),
        ("<Files logo*>", &["logo.png", "logo2.png"]),
        ("<FilesMatch \"^(a+)+$\">", &[]),
        (
            "<FilesMatch \"(^#.*#|\\.(bak|conf|dist|fla|in[ci]|log|orig|psd|sh|sql|sw[op])|~)$\">",
            &[],
        ),
        ("<FilesMatch \"^l.*o\\.png$\">", &["logo.png"]),
        ("<FilesMatch \"^l.+2\\.png$\">", &["logo2.png"]),
        ("<FilesMatch \"\\.png.*$\">", &["logo.png", "logo2.png"]),
        ("<FilesMatch \"(.*png)$\">", &["logo.png", "logo2.png"]),
        ("<FilesMatch \"\\.p..$\">", &["logo.png", "logo2.png"]),
        (
            "<FilesMatch \"\\.(?!png)\">",
            &["a.css", "a.csv", "a.js", "b.JS", "c.csv"],
        ),
        // Not understood, or all.
        ("<FilesMatch \"(a)\\1\">", everything),
        ("<FilesMatch \"\\.php|.*\">", everything),
        ("<FilesMatch \".*\">", everything),
        ("<FilesMatch \"\\D\">", everything),
        ("<FilesMatch \"[^a]\">", everything),
        ("<FilesMatch \"\\.(csv\">", everything),
        ("<Files *>", everything),
        ("<Files [a-z].csv>", everything),
    ] {
        let end = if rule.starts_with("<FilesM") {
            "</FilesMatch>"
        } else {
            "</Files>"
        };
        let rules = format!("Options -Indexes\n{rule}\n  Deny from all\n{end}\n");
        let rules = Rules::new(&directives(&rules));
        let is_closed = |name: &&str| rules.file(name) != Access::Open;
        let found: Vec<&str> = all.into_iter().filter(is_closed).collect();
        assert_eq!(found, closed, "{rule}");
    }
}

#[test]
fn a_rule_at_the_top_closes_a_folder() {
    let longer = PICO_RULES.replace("|vendor)", "|vendor|members)");
    let with = |rule: &str| format!("{PICO_RULES}\n{rule}\n");
    for rules in [
        longer,
        with("RewriteRule ^members/ - [F]"),
        with("RewriteRule ^members/ - [G,NC]"),
        with("RewriteRule \"^members/\" \"-\" [R=404,L]"),
        with("RewriteRule ^members/(.*)$ - [R=403]"),
        with("RewriteRule ^members(/.*)?$ /index.php?members$1 [L,QSA]"),
        with("RewriteRule ^/?members\\b - [forbidden]"),
        // A door with a script, or a page to sign in.
        with("RewriteRule ^members/(.*)$ gate.php?file=$1 [L]"),
        with("RewriteRule ^members/ https://site.example/login [R,L]"),
        with("RewriteCond %{REQUEST_URI} ^/members/\nRewriteRule .* - [F]"),
        with("RewriteCond %{REQUEST_FILENAME} -f\nRewriteRule ^members/ - [F]"),
        with("RewriteCond %{HTTP_COOKIE} !signed_in\nRewriteRule ^members/ - [F]"),
        with("RewriteRule !^(images|assets|themes|favicon) - [F]"),
        with("RedirectMatch 403 ^/members/"),
        with("RedirectMatch 404 /members(/|$)"),
        with("RedirectMatch gone \"^/members/.*$\""),
        with("Redirect 403 /members"),
        with("Redirect 404 /members/"),
        with("Redirect gone /members"),
        with("Redirect /members https://site.example/login"),
    ] {
        assert_eq!(
            access(&rules, "members/linked.jpg"),
            Access::Closed,
            "{rules}"
        );
        assert_eq!(access(&rules, "images/a.jpg"), Access::Open, "{rules}");
    }
}

#[test]
fn a_rule_that_is_not_clear_is_said_to_be() {
    for rule in [
        // They can't be read.
        "RewriteRule ^(?=mem)(?<name>bers)/ - [F]",
        "RewriteRule ^(a)\\1 - [F]",
        "RewriteRule ^members/ - [F,Odd]",
        "RewriteRule ^members/ - [S=1]",
        "RewriteRule ^members/",
        "RedirectMatch 403 ^/(a)\\1",
        "RedirectMatch ^/a",
        "SomethingNew members",
        "<FilesMatch \"^(a)\\1\">\nRequire all denied\n</FilesMatch>",
        "<If \"true\">\nRewriteRule ^members/ - [F]\n</If>",
        // They hang on something that nobody can know here.
        "RewriteCond %{HTTP_USER_AGENT} Chrome\nRewriteRule .* - [F]",
        "RewriteCond %{HTTPS} on\nRewriteRule ^members/ - [F]",
        "RewriteCond %{HTTPS} on [OR]\nRewriteCond %{QUERY_STRING} a\nRewriteRule ^members/ - [F]",
        "RewriteCond expr \"true\"\nRewriteRule ^members/ - [F]",
        // For a site in a folder of its server.
        "RewriteCond %{REQUEST_URI} ^/site/members/\nRewriteRule ^ - [F]",
        "RedirectMatch 403 ^/site/members/",
        "Redirect 403 /site/members",
    ] {
        assert_eq!(members(rule), Access::Unclear, "{rule}");
    }
}

#[test]
fn the_usual_rules_at_the_top_leave_the_files() {
    let old = [
        // 0.8 and 0.9.
        "RewriteEngine on\nRewriteBase /\n\nRewriteCond %{REQUEST_FILENAME} !-f\n\
         RewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule . index.php [L]\n\n\
         # Prevent file browsing\nOptions -Indexes -MultiViews",
        // 1.0.
        "<IfModule mod_rewrite.c>\nRewriteEngine On\n#RewriteBase /\n\
         RewriteCond %{REQUEST_FILENAME} !-f\nRewriteCond %{REQUEST_FILENAME} !-d\n\
         RewriteRule ^(.*)$ index.php?$1 [L,QSA]\n<IfModule mod_env.c>\n\
         SetEnv PICO_URL_REWRITING 1\n</IfModule>\n</IfModule>\n\
         RewriteRule ^(config|content|content-sample|lib|vendor)/.* - [R=404,L]\n\
         RewriteRule ^(CHANGELOG\\.md|composer\\.(json|lock|phar)) - [R=404,L]\n\
         RewriteRule (^\\.|/\\.) - [R=404,L]",
        PICO_RULES,
    ];
    let own = [
        "",
        "RewriteCond %{HTTPS} off\nRewriteRule ^(.*)$ https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{HTTPS} !=on\nRewriteRule ^ https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{SERVER_PORT} 80\nRewriteRule ^(.*)$ https://site.example/$1 [R,L]",
        "RewriteCond %{HTTP:X-Forwarded-Proto} !https\nRewriteRule (.*) https://%{SERVER_NAME}/$1 [R=301,L]",
        "RewriteCond %{HTTP_HOST} ^www\\.(.+)$ [NC]\nRewriteRule ^ https://%1%{REQUEST_URI} [R=301,L]",
        "RewriteCond %{HTTP_HOST} !^www\\. [NC]\nRewriteCond %{HTTP_HOST} !^$\n\
         RewriteRule ^/?(.*) http://www.%{HTTP_HOST}/$1 [L,R,NE]",
        // Nice addresses.
        "RewriteCond %{REQUEST_FILENAME} -f [OR]\nRewriteCond %{REQUEST_FILENAME} -d\n\
         RewriteRule ^ - [L]\nRewriteRule ^(.*)$ index.php?$1 [L,QSA]",
        "RewriteCond %{REQUEST_FILENAME} !-f\nRewriteRule ^([^.]+)/?$ $1.php [L]",
        "RewriteCond %{REQUEST_FILENAME}\\.html -f\nRewriteRule ^(.*)$ $1.html [NC,L]",
        "RewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule ^(.*)/$ /$1 [L,R=301]",
        "RewriteCond %{REQUEST_FILENAME} !-f\nRewriteCond %{REQUEST_URI} !(.*)/$\n\
         RewriteRule ^(.*)$ /$1/ [L,R=301]",
        "RewriteRule ^index\\.php$ - [L]\nRewriteRule ^index\\.(php|html)$ / [R=301,L]",
        "RewriteRule .* - [E=HTTP_AUTHORIZATION:%{HTTP:Authorization}]",
        "RewriteRule ^old-page/?$ /new-page [R=301,L]\nRedirect 301 /old /new\n\
         RedirectMatch 301 ^/blog/(.*)$ /news/$1\nRedirect permanent /feed.xml https://a.example/feed",
        "RewriteCond %{REQUEST_METHOD} ^(TRACE|TRACK)\nRewriteRule .* - [F]",
        "RewriteCond %{QUERY_STRING} (<|%3C)([^s]*s)+cript.*(>|%3E) [NC,OR]\n\
         RewriteCond %{QUERY_STRING} GLOBALS(=|\\[|\\%[0-9A-Z]{0,2})\nRewriteRule .* index.php [F]",
        "RewriteCond %{HTTP_REFERER} !^$\nRewriteCond %{HTTP_REFERER} !^https://site\\.example/ [NC]\n\
         RewriteRule \\.(jpe?g|png)$ - [F,NC]",
        "Redirect / https://site.example/",
        "SSLRequireSSL\nErrorDocument 404 /404\nHeader set X-Frame-Options DENY",
        // The version of PHP, as hosts and their panels write it.
        "<FilesMatch \\.php$>\nSetHandler \"proxy:unix:/run/php/php8.2-fpm.sock|fcgi://localhost\"\n\
         </FilesMatch>",
        "<Files *.php>\nSetHandler php82-fcgi\n</Files>",
        "<FilesMatch \\.php$>\nSetHandler \"proxy:fcgi://127.0.0.1:9000\"\n</FilesMatch>",
        "<IfModule mod_proxy_fcgi.c>\n<FilesMatch \"\\.(?:php|phtml)$\">\n\
         SetHandler proxy:unix:/run/php-fpm/www.sock|fcgi://php-fpm\n</FilesMatch>\n</IfModule>",
        "<FilesMatch \"\\.(php4|php5|php3|php2|php|phtml)$\">\n\
         SetHandler application/x-httpd-alt-php81___lsphp\n</FilesMatch>",
        "<IfModule mime_module>\n\
         AddHandler application/x-httpd-ea-php81 .php .php8 .phtml\n</IfModule>",
        "<FilesMatch \"\\.php$\">\nAddHandler application/x-httpd-ea-php81 .php .php8 .phtml\n\
         </FilesMatch>",
    ];
    for old in old {
        for own in own {
            for rules in [format!("{own}\n{old}"), format!("{old}\n{own}")] {
                // The last line of these is only for what comes after it.
                if own.contains("[OR]\nRewriteCond %{REQUEST_FILENAME} -d")
                    && !rules.starts_with(own)
                {
                    continue;
                }
                assert_eq!(
                    access(&rules, "members/linked.jpg"),
                    Access::Open,
                    "{rules}"
                );
            }
        }
    }
}

/// Another host can be another server, with a sign-in.
#[test]
fn a_rule_to_another_host_is_only_exempt_for_https_and_www() {
    for rule in [
        "RewriteCond %{REQUEST_URI} ^/members\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "Redirect /members https://intern.example.org/members",
        "RewriteRule ^members https://login.example.org%{REQUEST_URI} [R,L]",
        "RedirectMatch ^/members/(.*)$ https://login.example.org/members/$1",
    ] {
        assert_eq!(members(rule), Access::Closed, "{rule}");
    }
    for rule in [
        "RewriteCond %{HTTP_COOKIE} !session\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{HTTPS} off [OR]\nRewriteCond %{HTTP_COOKIE} !session\n\
         RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{HTTPS} off [OR]\nRewriteCond %{REQUEST_URI} !^/images\n\
         RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{REQUEST_URI} !^/images\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{REMOTE_ADDR} !^10\\.\nRewriteRule ^ https://login.example.org%{REQUEST_URI} [R,L]",
        "RewriteCond %{HTTP_USER_AGENT} Chrome\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{HTTPS} off\nRewriteCond %{REQUEST_URI} ^/members\n\
         RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RedirectMatch ^/(.*)$ https://login.example.org/$1",
        // For a site in a folder of its server.
        "RedirectMatch ^/site/members/ https://login.example.org/",
        "RedirectMatch ^/site/members/ /site/login",
        "RewriteCond %{HTTPS} off\nRewriteRule ^members/ https://login.example.org%{REQUEST_URI} [R,L]",
    ] {
        assert_eq!(members(rule), Access::Unclear, "{rule}");
    }
    for rule in [
        "RewriteCond %{HTTPS} off\nRewriteCond %{REQUEST_URI} !^/\\.well-known/acme-challenge/\n\
         RewriteRule ^(.*)$ https://%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{HTTP:X-Forwarded-Proto} =http [OR]\nRewriteCond %{HTTPS} off\n\
         RewriteRule ^ https://%{HTTP_HOST}%{REQUEST_URI} [R=301,L]",
        "RewriteBase /notes/\nRewriteCond %{HTTPS} off\n\
         RewriteRule ^(.*)$ https://site.example/notes/$1 [R=301,L]",
        "Redirect permanent / https://site.example/",
    ] {
        assert_eq!(members(rule), Access::Open, "{rule}");
    }
}

/// Lines that look harmless, but can put a door in front of files or pages.
#[test]
fn harmless_lines_with_something_odd_in_them_are_not_clear() {
    for rule in [
        "php_value auto_prepend_file \"/home/me/login.php\"",
        "php_value auto_append_file login.php",
        "AddHandler application/x-httpd-php .php .jpg",
        "AddType application/x-httpd-php .jpg",
        "AddHandler cgi-script .jpg",
        "ForceType application/x-httpd-php",
        "RewriteRule ^members/ - [T=application/x-httpd-php]",
        "RewriteRule ^members/ - [T=cgi-script]",
        "RewriteRule ^members/ - [R]",
        "RewriteCond %{REMOTE_ADDR} ^1\nRewriteRule ^members/ - [F]",
        "RewriteCond %{REQUEST_FILENAME} !-F\nRewriteRule ^members/ - [F]",
        "<Files index.php>\nRequire valid-user\n</Files>",
        "AddHandler my-door .jpg",
        "SetOutputFilter PHP",
        "DirectoryIndex login.php index.php",
        // PHP for more than its own files, and a handler that may be a door.
        "SetHandler application/x-httpd-php",
        "<FilesMatch \".\">\nSetHandler application/x-httpd-php\n</FilesMatch>",
        "<FilesMatch \"\\.php$\">\nSetHandler my-door\n</FilesMatch>",
        "<FilesMatch \"\\.php$\">\nSetHandler /login.php\n</FilesMatch>",
        "<FilesMatch \"\\.php$\">\nSetHandler proxy:http://php.example.org/\n</FilesMatch>",
        // The line about PHP opens nothing.
        "<FilesMatch \"\\.php$\">\nSetHandler application/x-httpd-php\nRequire valid-user\n\
         </FilesMatch>",
        "<Files index.php>\nRequire valid-user\n</Files>\n\
         <FilesMatch \"\\.php$\">\nSetHandler application/x-httpd-php\n</FilesMatch>",
        "<Files index.php>\nRequire valid-user\n</Files>\n\
         <FilesMatch \"\\.php$\">\nHeader set X-Robots-Tag none\n</FilesMatch>",
    ] {
        assert_eq!(members(rule), Access::Unclear, "{rule}");
    }
    for rule in [
        "AddHandler application/x-httpd-php81 .php .phtml",
        "AddType application/x-httpd-php .php",
        "AddType image/webp .webp",
        "AddType application/javascript .js\nAddType text/html .shtml\nAddHandler server-parsed .shtml",
        "DirectoryIndex index.php index.html\nAddOutputFilterByType DEFLATE text/html",
        "php_value auto_prepend_file none\nphp_value memory_limit 128M",
        "<FilesMatch \"\\.php$\">\nDeny from all\n</FilesMatch>\n<Files index.php>\nAllow from all\n</Files>",
    ] {
        assert_eq!(members(rule), Access::Open, "{rule}");
    }
}

/// What ordinary sites have there for speed and good order.
#[test]
fn common_lines_close_nothing() {
    for rule in [
        "<IfModule mod_expires.c>\nExpiresActive On\nExpiresDefault \"access plus 1 month\"\n\
         ExpiresByType text/html \"access plus 0 seconds\"\n</IfModule>",
        "<IfModule mod_deflate.c>\nAddOutputFilterByType DEFLATE text/html text/css\n\
         SetOutputFilter DEFLATE\nSetEnvIfNoCase Request_URI \\.(?:gif|jpe?g|png)$ no-gzip dont-vary\n\
         BrowserMatch ^Mozilla/4 gzip-only-text/html\nHeader append Vary User-Agent env=!dont-vary\n\
         </IfModule>",
        "<IfModule mod_headers.c>\n<FilesMatch \"\\.(js|css|png|jpg|woff2?)$\">\n\
         Header set Cache-Control \"max-age=31536000, public\"\n</FilesMatch>\n\
         Header always set Strict-Transport-Security \"max-age=31536000\" env=HTTPS\n\
         Header set X-Frame-Options SAMEORIGIN\nHeader unset ETag\n</IfModule>\nFileETag None",
        "<IfModule mod_mime.c>\nAddType font/woff2 .woff2\nAddType image/svg+xml svg svgz\n\
         AddEncoding gzip svgz\nAddCharset utf-8 .css .js\n</IfModule>\nAddDefaultCharset utf-8",
        "RewriteCond %{HTTPS} !=on\nRewriteRule ^(.*)$ https://%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{HTTPS} off\nRewriteRule .* https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{HTTP:X-Forwarded-Proto} !https\n\
         RewriteRule ^ https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{HTTP_HOST} !^www\\. [NC]\nRewriteRule ^(.*)$ https://www.%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{HTTP_HOST} ^www\\.(.+)$ [NC]\nRewriteRule ^ https://%1%{REQUEST_URI} [R=301,L]",
        "RewriteCond %{HTTP_USER_AGENT} ^.*(AhrefsBot|SemrushBot|HTTrack).*$ [NC]\nRewriteRule .* - [F,L]",
        "RewriteCond %{REQUEST_METHOD} ^(TRACE|TRACK)\nRewriteRule .* - [F]",
        "<FilesMatch \"(^\\.|\\.(bak|conf|ini|log|sh|sql|sw[op])|~)$\">\nRequire all denied\n</FilesMatch>",
        "<Files .htaccess>\nOrder allow,deny\nDeny from all\n</Files>",
        "<IfModule mod_php.c>\nphp_value upload_max_filesize 64M\nphp_flag display_errors Off\n</IfModule>",
        "<IfModule mime_module>\nAddHandler application/x-httpd-ea-php81 .php .php8 .phtml\n</IfModule>",
        "ErrorDocument 404 /404.html\nServerSignature Off\nOptions +FollowSymLinks -Indexes",
        "DirectoryIndex index.html index.htm index.php\nDefaultLanguage en",
        "Order allow,deny\nAllow from all\nDeny from 203.0.113.9 198.51.100.0/24 192.0.2.",
        "<RequireAll>\nRequire all granted\nRequire not ip 203.0.113.9 2001:db8::/32\n</RequireAll>",
        "Redirect 301 /old.html /new",
        "RewriteRule ^old/(.*)$ /new/$1 [R=301,L]",
    ] {
        assert_eq!(members(rule), Access::Open, "{rule}");
    }
}

/// Everybody has these lines, and no visitor with a browser meets them.
#[test]
fn rules_against_bots_close_nothing_and_those_for_browsers_are_not_clear() {
    let with = |wanted: &str| {
        members(&format!(
            "RewriteCond %{{HTTP_USER_AGENT}} {wanted}\nRewriteRule .* - [F]"
        ))
    };
    for bots in [
        "BadBot",
        "^BadBot [NC]",
        "(ahrefsbot|semrushbot|mj12bot) [NC]",
        "^$",
        "^(HTTrack|Wget) [NC,OR]\nRewriteCond %{HTTP_USER_AGENT} libwww-perl",
    ] {
        assert_eq!(with(bots), Access::Open, "{bots}");
    }
    for browsers in [
        "!BadBot",
        "!^$",
        "Mozilla",
        "(BadBot|Firefox)",
        "chrome/9 [NC]",
        "[Cc]hrome/9",
        "Safari",
        "Edg",
        ".*",
        "^.+$",
        "[a-z]",
        "(a)\\1",
        "BadBot [OR]\nRewriteCond %{HTTPS} on",
    ] {
        assert_eq!(with(browsers), Access::Unclear, "{browsers}");
    }
}

#[test]
fn pages_that_the_top_htaccess_closes_are_closed() {
    for rule in [
        "RewriteRule ^intern(/|$) - [F]",
        "RewriteRule ^intern(/|$) - [G]",
        "RewriteRule ^intern(/|$) - [R=404,L]",
        "RewriteRule ^intern/ - [F]\nRewriteRule ^intern$ - [F]",
        "RewriteCond %{REQUEST_URI} ^/intern\nRewriteRule ^ - [F]",
        "RewriteRule ^intern(/.*)?$ https://login.example.org/ [R,L]",
        "RewriteRule ^intern https://login.example.org%{REQUEST_URI} [R,L]",
        "RewriteCond %{HTTP_COOKIE} !session\nRewriteRule ^intern - [F]",
        "Redirect 403 /intern",
        "Redirect 404 /intern/",
        "Redirect gone /intern",
        "Redirect /intern https://login.example.org/intern",
        "RedirectMatch 403 ^/intern",
    ] {
        for rules in [
            format!("{PICO_RULES}\n{rule}\n"),
            format!("{rule}\n{PICO_RULES}"),
        ] {
            let (_dir, top) = top(&rules);
            for (page, wanted) in [
                ("intern/index", Access::Closed),
                ("intern/deep", Access::Closed),
                ("about", Access::Open),
                ("index", Access::Open),
            ] {
                assert_eq!(top.page(page).access, wanted, "{rules}: {page}");
            }
        }
    }
}

#[test]
fn other_rules_leave_the_pages() {
    for (rule, is_clear) in [
        ("", true),
        ("RewriteRule ^(config|intern)(/|$) index.php [L]", true),
        (
            "RewriteRule ^(.*)/$ https://site.example/$1 [R=301,L]",
            true,
        ),
        ("RewriteRule ^(.*)/$ /$1 [R=301,L]", true),
        ("RewriteRule ^(.*[^/])$ /$1/ [R=301,L]", true),
        ("RewriteRule ^public/ - [F]", true),
        ("RewriteRule ^intern(/|$) /login [R,L]", false),
        ("RewriteRule ^intern(/|$) gate.php [L]", false),
        ("Redirect /intern /login", false),
        ("RewriteCond %{HTTPS} on\nRewriteRule ^intern - [F]", false),
        ("RedirectMatch 403 ^/site/intern", false),
        ("SomethingNew yes", false),
    ] {
        let (_dir, top) = top(&format!("{rule}\n{PICO_RULES}"));
        let found = top.page("intern/deep").access;
        assert_ne!(found, Access::Closed, "{rule}");
        let is_open = found == Access::Open && top.unclear.is_empty();
        assert_eq!(is_open, is_clear, "{rule}");
    }
}

/// A block for names of files counts for a page too: for the first name on its way
/// that isn't there.
#[test]
fn a_block_for_files_closes_a_page() {
    let block = |name: &str| format!("<Files {name}>\nRequire all denied\n</Files>");
    for (name, page, wanted) in [
        ("a", "a/b", Access::Closed),
        ("b", "a/b", Access::Open),
        ("b", "images/b", Access::Closed),
    ] {
        let (_dir, top) = top(&block(name));
        assert_eq!(top.page(page).access, wanted, "{name}: {page}");
    }
}
