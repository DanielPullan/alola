//! Against an `sshd` of our own, with its own keys, on this computer only.

use std::cell::Cell;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::Duration;

use super::*;
use crate::publish::sftp::{base, check, explained, listed, quoted};

const SSHD: [&str; 3] = ["/usr/sbin/sshd", "/usr/local/sbin/sshd", "/usr/bin/sshd"];

struct Server {
    case: Case,
    sshd: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.sshd.kill();
        let _ = self.sshd.wait();
    }
}

fn make_key(place: &Path, passphrase: &str) {
    let mut keygen = Command::new("ssh-keygen");
    keygen.args(["-q", "-t", "ed25519", "-C", "test", "-N", passphrase, "-f"]);
    assert!(keygen.arg(place).status().unwrap().success());
}

impl Server {
    /// `None` if this computer has no `sshd`, which a test then says.
    fn start(options: &str) -> Option<Server> {
        let Some(sshd) = SSHD.iter().find(|path| Path::new(path).exists()) else {
            eprintln!("skipped, as there is no sshd here");
            return None;
        };
        let case = Case::new();
        make_key(&case.at("host"), "");
        make_key(&case.at("client"), "");
        fs::copy(case.at("client.pub"), case.at("allowed")).unwrap();
        write(&case.at("ssh_config"), "IdentityAgent none\n");
        // Somebody else can take the free port before our server does.
        let mut case = Some(case);
        for _ in 0..20 {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            drop(listener);
            let own = case.take().unwrap();
            let sshd = Server::run(sshd, &own, port, options);
            let mut server = Server {
                sshd,
                case: own,
                port,
            };
            if server.listens() {
                return Some(server);
            }
            case = Some(std::mem::replace(&mut server.case, Case::new()));
        }
        panic!("sshd found no free port");
    }

    fn run(sshd: &str, case: &Case, port: u16, options: &str) -> Child {
        let at = |name: &str| case.at(name).display().to_string();
        let config = format!(
            "ListenAddress 127.0.0.1\nPort {port}\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\n\
             StrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
             Subsystem sftp internal-sftp {options}\n",
            at("host"),
            at("allowed"),
        );
        write(&case.at("sshd_config"), &config);
        let mut command = Command::new(sshd);
        command.args(["-D", "-e", "-f", &at("sshd_config")]);
        let log = File::create(case.at("sshd.log")).unwrap();
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        command.spawn().unwrap()
    }

    /// Whether it is our server that listens there. `false` if its port was taken.
    fn listens(&mut self) -> bool {
        let line = format!("Server listening on 127.0.0.1 port {}", self.port);
        let mut log = String::new();
        for _ in 0..200 {
            let ended = self.sshd.try_wait().unwrap().is_some();
            log = fs::read_to_string(self.case.at("sshd.log")).unwrap();
            if log.contains(&line) {
                return true;
            }
            if ended && log.contains("Address already in use") {
                return false;
            }
            assert!(!ended, "sshd doesn't start: {log}");
            sleep(Duration::from_millis(50));
        }
        panic!("sshd doesn't start: {log}");
    }

    fn way(&self, folder: &str) -> Sftp {
        Sftp {
            host: "127.0.0.1".into(),
            port: Some(self.port),
            user: None,
            folder: folder.into(),
            key: Some(self.case.at("client").display().to_string()),
            site_itself: false,
        }
    }

    fn publisher_of(&self, way: Sftp) -> Publisher {
        // With a space, as on a Mac.
        let own = self.case.at("the app/own");
        let mut publisher = Publisher::new(Way::Sftp(way), &self.case.at("site"), &own).unwrap();
        publisher.tools.ssh_config = Some(self.case.at("ssh_config"));
        publisher
    }

    /// One that knows the server.
    fn publisher(&self) -> Publisher {
        let publisher = self.publisher_of(self.way(self.case.at("target").to_str().unwrap()));
        if !self.case.at("the app/own/known_hosts").exists() {
            let trouble = publisher.test().unwrap_err();
            let print = trouble.fingerprint.as_ref();
            let print = print.unwrap_or_else(|| {
                let log = fs::read_to_string(self.case.at("sshd.log")).unwrap();
                panic!("no fingerprint: {trouble:?}\n{log}");
            });
            publisher.accept(print).unwrap();
        }
        publisher
    }

    fn code(&self, way: Sftp) -> &'static str {
        self.publisher_of(way).test().unwrap_err().code
    }
}

#[test]
fn a_server_gets_changes_and_loses_what_is_gone() {
    let Some(server) = Server::start("") else {
        return;
    };
    publishes_changes_and_removes(&server.case, &server.publisher());
}

#[test]
fn a_change_by_hand_on_a_server_stops_all() {
    let Some(server) = Server::start("") else {
        return;
    };
    a_change_by_hand_stops_all(&server.case, &server.publisher());
}

#[test]
fn a_server_goes_on_after_a_crash() {
    let Some(server) = Server::start("") else {
        return;
    };
    goes_on_after_a_crash(&server.case, &|| server.publisher());
}

#[test]
fn an_old_server_that_cannot_replace_files_works_too() {
    let Some(server) = Server::start("-P posix-rename") else {
        return;
    };
    publishes_changes_and_removes(&server.case, &server.publisher());
    let Some(server) = Server::start("-P posix-rename") else {
        return;
    };
    goes_on_after_a_crash(&server.case, &|| server.publisher());
}

#[test]
fn an_edit_on_a_server_during_the_run_is_seen() {
    let Some(server) = Server::start("") else {
        return;
    };
    an_edit_during_the_run_is_seen(&server.case, &server.publisher());
}

#[test]
fn an_unfinished_file_on_a_server_is_read_before_it_counts() {
    let Some(server) = Server::start("") else {
        return;
    };
    an_unfinished_file_is_read_before_it_counts(&server.case, &server.publisher());
}

#[test]
fn a_run_to_a_server_stops_when_asked() {
    let Some(server) = Server::start("") else {
        return;
    };
    stops_when_asked(&server.case, server.publisher());
}

#[test]
fn a_strange_file_with_another_form_of_a_name_stays_on_a_server() {
    let Some(server) = Server::start("") else {
        return;
    };
    let case = &server.case;
    let publisher = server.publisher();
    write(&case.at("target/cafe\u{301}.html"), "theirs");
    case.build(&[("caf\u{e9}.html", "ours")]);
    if !case.is_same("cafe\u{301}", "caf\u{e9}") {
        return eprintln!("skipped, as this disk tells the two names apart");
    }
    assert_eq!(case.plan(&publisher).by_hand.len(), 1);
}

#[test]
fn a_server_that_says_nothing_is_given_up() {
    let Some(mut server) = Server::start("") else {
        return;
    };
    drop(server.publisher());
    server.sshd.kill().unwrap();
    server.sshd.wait().unwrap();
    let sshd = SSHD.iter().find(|path| Path::new(path).exists()).unwrap();
    // It lets the app in, and then has no word for it.
    let config = fs::read_to_string(server.case.at("sshd_config")).unwrap();
    let silent = config.replace("internal-sftp", "/bin/sleep 20");
    write(&server.case.at("silent_config"), &silent);
    let mut command = Command::new(sshd);
    command
        .args(["-D", "-e", "-f"])
        .arg(server.case.at("silent_config"));
    let log = File::create(server.case.at("sshd.log")).unwrap();
    server.sshd = command.stderr(log).spawn().unwrap();
    assert!(server.listens());
    let mut publisher = server.publisher();
    publisher.tools.silence = Duration::from_secs(2);
    let start = std::time::Instant::now();
    assert_eq!(publisher.test().unwrap_err().code, "no_answer");
    assert!(start.elapsed() < Duration::from_secs(15));
}

#[test]
fn nothing_is_removed_through_a_link() {
    let Some(server) = Server::start("") else {
        return;
    };
    let case = &server.case;
    let publisher = server.publisher();
    case.build(&[("index.html", "i"), ("img/a.png", "a")]);
    case.go(&publisher);
    // The owner moved the folder, and left a link.
    fs::rename(case.at("target/img"), case.at("precious")).unwrap();
    std::os::unix::fs::symlink(case.at("precious"), case.at("target/img")).unwrap();
    case.build(&[("index.html", "i")]);
    assert!(case.plan(&publisher).removed.is_empty());
    case.go(&publisher);
    assert_eq!(all(&case.at("precious")), texts(&[("a.png", "a")]));
}

#[test]
fn a_strange_file_of_another_size_is_not_fetched() {
    let Some(server) = Server::start("") else {
        return;
    };
    let case = &server.case;
    let publisher = server.publisher();
    case.build(&[("video.mp4", "small")]);
    let place = case.at("target/video.mp4");
    fs::write(&place, "a large one").unwrap();
    // It couldn't be read, so a try to fetch it would be an error.
    fs::set_permissions(&place, fs::Permissions::from_mode(0o000)).unwrap();
    let plan = case.plan(&publisher);
    assert_eq!(plan.by_hand[0].file, "video.mp4");
}

#[test]
fn a_folder_with_a_new_case_loses_nothing_on_a_server() {
    let Some(server) = Server::start("") else {
        return;
    };
    a_folder_changes_its_case(&server.case, &server.publisher());
}

#[test]
fn any_name_arrives_as_it_is() {
    let Some(server) = Server::start("") else {
        return;
    };
    let publisher = server.publisher();
    let names = [
        "-rf",
        " lead and trail ",
        "a*b[1]?.png",
        "a*b/x{a,b}~$HOME%41`id`;ls|&!.txt",
        "aXb.png",
        "it's \"q\" #x.txt",
        "\"",
        "é/日本 🏝.md",
        "#x",
        "sftp> x",
        "\\303.txt",
        "a\nrm b",
    ];
    let files: Vec<(&str, &str)> = names.iter().map(|name| (*name, *name)).collect();
    let (good, bad) = files.split_at(names.len() - 2);
    server.case.build(&files);
    let plan = server.case.plan(&publisher);
    assert_eq!(plan.problems.len(), bad.len(), "{plan:?}");
    assert_eq!(plan.new.len(), good.len());
    publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    assert_eq!(server.case.there(), texts(good));
    assert!(server.case.plan(&publisher).is_empty());

    // One with a `*` takes nothing else with it.
    let less: Vec<_> = good
        .iter()
        .filter(|(name, _)| !name.starts_with("a*b"))
        .copied()
        .collect();
    let less: Vec<_> = less.iter().map(|(name, _)| (*name, "changed")).collect();
    server.case.build(&less);
    server.case.go(&publisher);
    assert_eq!(server.case.there(), texts(&less));
    server.case.build(&[("index.html", "i")]);
    server.case.go(&publisher);
    assert_eq!(server.case.there(), texts(&[("index.html", "i")]));
}

#[test]
fn files_can_be_read_by_the_web_server() {
    let Some(server) = Server::start("") else {
        return;
    };
    server.case.build(&[("a.html", "a")]);
    let private = fs::Permissions::from_mode(0o600);
    fs::set_permissions(server.case.at("built/a.html"), private).unwrap();
    server.case.go(&server.publisher());
    let about = fs::metadata(server.case.at("target/a.html")).unwrap();
    assert_eq!(about.permissions().mode() & 0o777, 0o644);
}

#[test]
fn a_server_is_only_trusted_after_its_fingerprint_was_accepted() {
    let Some(mut server) = Server::start("") else {
        return;
    };
    let target = server.case.at("target").display().to_string();
    let publisher = server.publisher_of(server.way(&target));
    let known = server.case.at("the app/own/known_hosts");
    let trouble = publisher.test().unwrap_err();
    assert_eq!(trouble.code, NEW_SERVER);
    let shown = trouble.fingerprint.unwrap();
    let mut keygen = Command::new("ssh-keygen");
    let printed = keygen
        .arg("-lf")
        .arg(server.case.at("host.pub"))
        .output()
        .unwrap()
        .stdout;
    assert!(
        String::from_utf8(printed).unwrap().contains(&shown),
        "{shown}"
    );
    assert!(!known.exists());
    assert_eq!(
        publisher.accept("SHA256:other").unwrap_err().code,
        CHANGED_SERVER
    );
    assert!(!known.exists());
    publisher.accept(&shown).unwrap();
    let tested = publisher.test().unwrap();
    assert!(tested.notes.is_empty(), "{tested:?}");
    assert!(server.case.there().is_empty());

    // Another server in its place.
    server.sshd.kill().unwrap();
    server.sshd.wait().unwrap();
    for name in ["host", "host.pub"] {
        fs::remove_file(server.case.at(name)).unwrap();
    }
    // Of another kind, which `ssh` calls an unknown one.
    let mut keygen = Command::new("ssh-keygen");
    keygen.args(["-q", "-t", "ecdsa", "-N", "", "-f"]);
    assert!(
        keygen
            .arg(server.case.at("host"))
            .status()
            .unwrap()
            .success()
    );
    let sshd = SSHD.iter().find(|path| Path::new(path).exists()).unwrap();
    server.sshd = Server::run(sshd, &server.case, server.port, "");
    assert!(server.listens());
    let trouble = publisher.test().unwrap_err();
    assert_eq!(trouble.code, CHANGED_SERVER);
    let new = trouble.fingerprint.unwrap();
    assert_ne!(new, shown);
    publisher.accept(&new).unwrap();
    publisher.test().unwrap();
    assert_eq!(fs::read_to_string(known).unwrap().lines().count(), 1);
}

#[test]
fn each_usual_cause_of_trouble_has_its_own_answer() {
    let Some(server) = Server::start("") else {
        return;
    };
    let target = server.case.at("target").display().to_string();
    server.publisher();
    let way = || server.way(&target);

    assert_eq!(server.code(server.way("/none/here")), "no_folder");
    fs::create_dir(server.case.at("shut")).unwrap();
    let shut = server.case.at("shut");
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o555)).unwrap();
    assert_eq!(server.code(server.way(shut.to_str().unwrap())), "no_right");

    make_key(&server.case.at("other"), "");
    make_key(&server.case.at("locked"), "secret words");
    let with_key = |name: &str| Sftp {
        key: Some(server.case.at(name).display().to_string()),
        ..way()
    };
    assert_eq!(server.code(with_key("other")), "sign_in");
    let trouble = server.publisher_of(with_key("locked")).test().unwrap_err();
    assert_eq!(trouble.code, "locked_key");
    assert!(trouble.hint.contains("ssh-add"), "{trouble}");
    assert_eq!(server.code(with_key("client.pub")), "settings");
    assert_eq!(server.code(with_key("none")), "settings");
    fs::copy(server.case.at("client"), server.case.at("open")).unwrap();
    fs::set_permissions(server.case.at("open"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(server.code(with_key("open")), "open_key");

    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let refused = Sftp {
        port: Some(free),
        ..way()
    };
    assert_eq!(server.code(refused), "refused");

    let mut publisher = server.publisher();
    publisher.tools.env = vec![("PATH", "/nowhere".into())];
    assert_eq!(publisher.test().unwrap_err().code, "no_program");
}

#[test]
fn a_connection_that_breaks_is_said_and_continued() {
    let Some(server) = Server::start("") else {
        return;
    };
    let publisher = server.publisher();
    let names: Vec<String> = (0..150).map(|at| format!("p{at:03}.html")).collect();
    let text = "x".repeat(200_000);
    let files: Vec<(&str, &str)> = names.iter().map(|name| (&**name, &*text)).collect();
    server.case.build(&files);
    let plan = server.case.plan(&publisher);
    let is_cut = Cell::new(false);
    let trouble = publisher.go(&plan, Hand::Stop, &mut |step| {
        if step.done >= 3 && !is_cut.replace(true) {
            // Only what our own sshd has started.
            let sshd = server.sshd.id().to_string();
            Command::new("pkill").args(["-P", &sshd]).status().unwrap();
        }
    });
    assert_eq!(trouble.unwrap_err().code, "connection");
    let there = server.case.there();
    assert!(!there.is_empty() && there.keys().all(|name| name.contains(".alola-new-")));
    let plan = server.case.plan(&publisher);
    assert!(plan.by_hand.is_empty());
    let mut first = None;
    publisher
        .go(&plan, Hand::Stop, &mut |step| {
            first.get_or_insert(step.done);
        })
        .unwrap();
    assert!(first.unwrap() >= 2, "it sent all of them again");
    assert_eq!(server.case.there(), texts(&files));
}

#[test]
fn the_site_itself_goes_without_what_is_only_for_here() {
    let Some(server) = Server::start("") else {
        return;
    };
    let good = [
        "content/index.md",
        "content/_meta.md",
        "config/config.yml",
        "themes/a/index.twig",
        "assets/a.png",
        "assets/.htaccess",
        "backup.zip",
        "dump.sql",
        "content/a.md~",
    ];
    let bad = [
        ".git/config",
        ".env",
        "vendor/a.php",
        "node_modules/b.js",
        "config/id_rsa",
        "server.pem",
        ".DS_Store",
    ];
    for name in good.iter().chain(&bad) {
        write(&server.case.at("site").join(name), name);
    }
    let late = "Bag Attributes\n-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\n";
    write(&server.case.at("site/server.pem"), late);
    let known = server.publisher();
    let Way::Sftp(way) = &known.way else { panic!() };
    let publisher = server.publisher_of(Sftp {
        site_itself: true,
        ..way.clone()
    });
    assert!(!publisher.needs_build() && known.needs_build());
    let plan = publisher.plan(None).unwrap();
    assert!(plan.problems[0].contains("config/id_rsa"), "{plan:?}");
    assert!(plan.problems[1].contains("server.pem"), "{plan:?}");
    assert!(plan.problems[2].contains("content/_meta.md"), "{plan:?}");
    assert!(
        plan.problems[3].ends_with("backup.zip, content/a.md~, dump.sql"),
        "{plan:?}"
    );
    publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    let files: Vec<(&str, &str)> = good.iter().map(|name| (*name, *name)).collect();
    assert_eq!(server.case.there(), texts(&files));

    // Back to plain files: the settings don't stay on the server.
    server.case.build(&[("index.html", "i")]);
    server.case.go(&known);
    assert_eq!(server.case.there(), texts(&[("index.html", "i")]));
}

#[test]
fn a_folder_that_cannot_be_read_is_no_empty_folder() {
    let Some(server) = Server::start("") else {
        return;
    };
    let shut = server.case.at("target/blog");
    fs::create_dir(&shut).unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
    server.case.build(&[("blog/a.html", "a")]);
    let result = server.publisher().plan(Some(&server.case.at("built")));
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(result.unwrap_err().code, "no_right");
}

#[test]
fn a_link_on_a_server_is_not_followed_but_for_the_folder_itself() {
    let Some(server) = Server::start("") else {
        return;
    };
    let link = server.case.at("link");
    std::os::unix::fs::symlink(server.case.at("target"), &link).unwrap();
    server.publisher();
    let publisher = server.publisher_of(server.way(link.to_str().unwrap()));
    server.case.build(&[("a.html", "a")]);
    server.case.go(&publisher);
    assert_eq!(server.case.there(), texts(&[("a.html", "a")]));

    fs::create_dir(server.case.at("elsewhere")).unwrap();
    std::os::unix::fs::symlink(server.case.at("elsewhere"), server.case.at("target/blog")).unwrap();
    server.case.build(&[("blog/a.html", "a")]);
    let trouble = publisher.plan(Some(&server.case.at("built"))).unwrap_err();
    assert_eq!(trouble.code, "in_the_way");
    fs::remove_file(server.case.at("target/blog")).unwrap();
    write(&server.case.at("target/blog"), "a file");
    let trouble = publisher.plan(Some(&server.case.at("built"))).unwrap_err();
    assert_eq!(trouble.code, "in_the_way");
}

#[test]
fn no_setting_can_be_anything_else() {
    let good = Sftp {
        host: "example.com".into(),
        port: None,
        user: Some("ann.b@example.com".into()),
        folder: "www/my site".into(),
        key: Some("~/.ssh/id_ed25519".into()),
        site_itself: false,
    };
    check(&good).unwrap();
    for host in ["::1", "my-server", "10.0.0.1"] {
        let way = Sftp {
            host: host.into(),
            ..good.clone()
        };
        check(&way).unwrap();
    }
    for host in [
        "",
        "-oProxyCommand=x",
        "a b",
        "a\nProxyCommand x",
        "a:b",
        "*",
        "a,b",
        "!a",
        "ann@a.org",
        "sftp://a.org",
        "a.org/x",
        "a%h",
        "münchen.de",
        "a\"b",
        "$(id)",
    ] {
        let way = Sftp {
            host: host.into(),
            ..good.clone()
        };
        assert_eq!(check(&way).unwrap_err().code, "settings", "{host}");
    }
    for user in ["-l", "a b", "a\nb", "%u", "a\"", "$x", "a;b"] {
        let way = Sftp {
            user: Some(user.into()),
            ..good.clone()
        };
        assert!(check(&way).is_err(), "{user}");
    }
    for folder in ["", "a\nrm x", "../x", "a/../b", "a\\b", "~bob/x"] {
        let way = Sftp {
            folder: folder.into(),
            ..good.clone()
        };
        assert!(check(&way).is_err(), "{folder}");
    }
    for key in ["id_rsa", "/a\"b", "/a\nb", "/${HOME}/x", "-i"] {
        let way = Sftp {
            key: Some(key.into()),
            ..good.clone()
        };
        assert!(check(&way).is_err(), "{key}");
    }
    let way = Sftp {
        port: Some(0),
        ..good
    };
    assert!(check(&way).is_err());

    for (folder, path) in [
        ("/", ""),
        ("/var//www/", "/var/www"),
        (".", "."),
        ("~", "."),
        ("~/www", "./www"),
        ("-x", "./-x"),
        ("./a/./b", "./a/b"),
    ] {
        assert_eq!(base(folder), path, "{folder}");
    }
    assert_eq!(quoted("./a \"b\"*"), r#""./a \"b\"*""#);
}

#[test]
fn lists_of_any_server_are_understood() {
    let is = |line: &str, name: &str, size: u64, time: &str| {
        let (found, there) = listed(line).unwrap();
        assert_eq!(
            (&*found, there.size, &*there.time),
            (name, size, time),
            "{line}"
        );
    };
    is(
        "-rw-r--r--    ? dan      wheel           4 Dec 24 11:35 ./srv/si te/ lead ",
        " lead ",
        4,
        "Dec 24 11:35",
    );
    is(
        "-rw-r--r--    1 501      domain users    4 Jan  4  2024 /x/a",
        "a",
        4,
        "Jan 4 2024",
    );
    is(
        r"-rw-r--r--    1 1 1 0 Jan 14 2024 ./\303\251.md",
        "é.md",
        0,
        "Jan 14 2024",
    );
    assert!(listed("total 12").is_none());
}

#[test]
fn the_messages_of_sftp_get_an_explanation() {
    for (text, code) in [
        (
            "ssh: Could not resolve hostname x.invalid: nodename nor servname provided",
            "no_such_host",
        ),
        (
            "ssh: connect to host 1.2.3.4 port 22: Operation timed out",
            "no_answer",
        ),
        (
            "Received disconnect from 1.2.3.4: 2: Too many authentication failures",
            "sign_in",
        ),
        (
            "Unable to negotiate with 1.2.3.4 port 22: no matching host key type found.",
            "old_server",
        ),
        (
            "subsystem request failed on channel 0\nConnection closed",
            "no_sftp",
        ),
        ("Received message too long 1416128883", "no_sftp"),
        (
            "kex_exchange_identification: Connection closed by remote host",
            "connection",
        ),
    ] {
        assert_eq!(explained(text, "x.org", true).code, code, "{text}");
    }
    for (text, code) in [
        ("write remote \"/a/b\": Failure", "server"),
        (
            "write remote \"/a/b\": No space left on device",
            "disk_full",
        ),
        ("dest open \"/a/b\": Permission denied", "no_right"),
        ("Can't ls: \"/a\" not found", "no_folder"),
    ] {
        let trouble = explained(text, "x.org", false);
        assert_eq!(trouble.code, code, "{text}");
        assert!(!trouble.hint.is_empty());
    }
}
