//! With repositories in temporary folders, and without the person's own settings.

use super::*;

struct Repository {
    case: Case,
}

/// `git` as the person would use it.
fn git(folder: &Path, home: &Path, args: &[&str]) -> String {
    let mut git = Command::new("git");
    git.current_dir(folder).args(args);
    for (name, value) in env(home) {
        git.env(name, value);
    }
    let output = git.output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {args:?}: {errors}");
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

fn env(home: &Path) -> Vec<(&'static str, String)> {
    let home = home.to_str().unwrap();
    vec![
        ("GIT_CONFIG_GLOBAL", format!("{home}/gitconfig")),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ("HOME", home.into()),
        ("XDG_CONFIG_HOME", home.into()),
    ]
}

impl Repository {
    fn new() -> Repository {
        let case = Case::new();
        fs::create_dir(case.at("home")).unwrap();
        let settings =
            "[user]\nname = Ann\nemail = ann@example.com\n[init]\ndefaultBranch = main\n";
        write(&case.at("home/gitconfig"), settings);
        let repository = Repository { case };
        repository.git("target", &["init", "--quiet", "--bare"]);
        repository.git("site", &["init", "--quiet"]);
        let target = repository.case.at("target");
        repository.git(
            "site",
            &["remote", "add", "origin", target.to_str().unwrap()],
        );
        repository.write("content/index.md", "one");
        repository
    }

    fn git(&self, folder: &str, args: &[&str]) -> String {
        git(&self.case.at(folder), &self.case.at("home"), args)
    }

    fn write(&self, name: &str, text: &str) {
        write(&self.case.at("site").join(name), text);
    }

    fn publisher_in(&self, folder: &str, way: Way) -> Publisher {
        let site = self.case.at(folder);
        let mut publisher = Publisher::new(way, &site, &self.case.at("own")).unwrap();
        publisher.tools.env = env(&self.case.at("home"));
        publisher
    }

    fn publisher(&self) -> Publisher {
        self.publisher_in("site", usual())
    }

    fn go(&self) -> Done {
        let publisher = self.publisher();
        let plan = publisher.plan(None).unwrap();
        publisher.go(&plan, Hand::Stop, &mut quiet).unwrap()
    }

    fn refusal(&self) -> Trouble {
        self.publisher().plan(None).unwrap_err()
    }

    /// The files of the branch on the remote.
    fn there(&self) -> Vec<String> {
        let files = self.git("target", &["ls-tree", "-r", "--name-only", "main"]);
        files.lines().map(str::to_owned).collect()
    }
}

fn usual() -> Way {
    Way::from_json(&json!({ "way": "git" })).unwrap()
}

#[test]
fn it_commits_what_the_plan_shows_and_pushes_it() {
    let site = Repository::new();
    let publisher = site.publisher();
    let tested = publisher.test().unwrap();
    assert!(tested.text.contains("branch main"), "{tested:?}");
    site.write("content/é x.md", "x");
    site.write(".gitignore", "cache/\n");
    site.write("cache/a", "a");
    let plan = publisher.plan(None).unwrap();
    assert_eq!(
        plan.new,
        [".gitignore", "content/index.md", "content/é x.md"]
    );
    assert!(
        site.git("site", &["status", "--porcelain"])
            .starts_with("??")
    );
    let done = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    assert_eq!((done.sent, done.removed), (3, 0));
    assert_eq!(site.git("site", &["status", "--porcelain"]), "");
    let heads = ["rev-parse", "main"];
    assert_eq!(site.git("site", &heads), site.git("target", &heads));
    let said = site.git("target", &["log", "-1", "--format=%an %s", "main"]);
    assert_eq!(said, "Ann Publish the site: 3 new");
    publisher.test().unwrap();
    assert!(publisher.plan(None).unwrap().is_empty());
    assert!(publisher.last().when.is_some());

    site.write("content/index.md", "two");
    fs::remove_file(site.case.at("site/content/é x.md")).unwrap();
    site.write("content/_draft.md", "d");
    let plan = publisher.plan(None).unwrap();
    assert_eq!(plan.new, ["content/_draft.md"]);
    assert_eq!(plan.changed, ["content/index.md"]);
    assert_eq!(plan.removed, ["content/é x.md"]);
    assert!(plan.problems[0].contains("content/_draft.md"), "{plan:?}");
    publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    assert_eq!(
        site.there(),
        [".gitignore", "content/_draft.md", "content/index.md"]
    );
}

#[test]
fn only_the_folder_of_the_site_is_committed() {
    let site = Repository::new();
    site.write("other.txt", "o");
    site.git("site", &["add", "--all"]);
    site.git("site", &["commit", "--quiet", "-m", "x"]);
    site.write("other.txt", "staged");
    site.write("third.txt", "staged");
    site.git("site", &["add", "other.txt", "third.txt"]);
    site.write("my blog/content/index.md", "blog");
    let publisher = site.publisher_in("site/my blog", usual());
    let plan = publisher.plan(None).unwrap();
    assert_eq!(plan.new, ["my blog/content/index.md"]);
    assert!(plan.changed.is_empty());
    assert_eq!(plan.waiting, 1);

    let pages = add_pages_file(&publisher, true).unwrap();
    let text = fs::read_to_string(&pages).unwrap();
    assert!(text.contains("\n  SITE: \"my blog\"\n"), "{text}");
    assert!(text.contains("branches: [\"main\"]"), "{text}");
    assert!(
        text.contains("\n  schedule:\n    - cron: \"17 6 * * *\"\n"),
        "{text}"
    );
    assert_eq!(add_pages_file(&publisher, true).unwrap_err().code, "exists");
    let old = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap_err();
    assert_eq!(old.code, OLD_PLAN);

    let plan = publisher.plan(None).unwrap();
    assert_eq!(
        plan.new,
        [".github/workflows/pages.yml", "my blog/content/index.md"]
    );
    publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    let status = site.git("site", &["status", "--porcelain"]);
    assert_eq!(status, "M  other.txt\nA  third.txt");
    assert_eq!(site.git("target", &["show", "main:other.txt"]), "o");
}

#[test]
fn a_remote_that_is_ahead_is_never_overwritten() {
    let site = Repository::new();
    site.go();
    let target = site.case.at("target");
    site.git(
        "",
        &["clone", "--quiet", target.to_str().unwrap(), "second"],
    );
    write(&site.case.at("second/content/theirs.md"), "t");
    site.git("second", &["add", "--all"]);
    site.git("second", &["commit", "--quiet", "-m", "theirs"]);
    site.write("content/index.md", "mine");
    let plan = site.publisher().plan(None).unwrap();
    site.git("second", &["push", "--quiet"]);
    let before = site.git("target", &["rev-parse", "main"]);
    let head = site.git("site", &["rev-parse", "main"]);
    let trouble = site
        .publisher()
        .go(&plan, Hand::Replace, &mut quiet)
        .unwrap_err();
    assert_eq!(trouble.code, "behind");
    assert_eq!(site.refusal().code, "behind");
    assert_eq!(site.git("target", &["rev-parse", "main"]), before);
    assert_eq!(site.git("site", &["rev-parse", "main"]), head);
}

#[cfg(unix)]
#[test]
fn a_push_that_was_refused_is_made_up_for() {
    use std::os::unix::fs::PermissionsExt;
    let site = Repository::new();
    let hook = site.case.at("target/hooks/pre-receive");
    write(&hook, "#!/bin/sh\necho no; exit 1\n");
    fs::set_permissions(&hook, PermissionsExt::from_mode(0o755)).unwrap();
    let publisher = site.publisher();
    let plan = publisher.plan(None).unwrap();
    let trouble = publisher.go(&plan, Hand::Stop, &mut quiet).unwrap_err();
    assert_eq!(trouble.code, "push_refused");
    assert!(trouble.text.contains("hook declined"), "{trouble}");
    fs::remove_file(hook).unwrap();
    let plan = publisher.plan(None).unwrap();
    assert!(plan.new.is_empty() && !plan.is_empty());
    assert_eq!(plan.waiting, 1);
    publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    assert_eq!(site.there(), ["content/index.md"]);
}

#[cfg(unix)]
#[test]
fn programs_of_a_strange_repository_never_run() {
    use std::os::unix::fs::PermissionsExt;
    let site = Repository::new();
    let ran = site.case.at("ran");
    let script = format!("#!/bin/sh\ntouch '{}'\ncat\n", ran.display());
    let program = site.case.at("program");
    write(&program, &script);
    fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    for hook in [
        "pre-commit",
        "commit-msg",
        "post-commit",
        "pre-push",
        "reference-transaction",
        "post-index-change",
    ] {
        fs::copy(&program, site.case.at("site/.git/hooks").join(hook)).unwrap();
    }
    site.git(
        "site",
        &["config", "core.fsmonitor", program.to_str().unwrap()],
    );
    let publisher = site.publisher();
    let tested = publisher.test().unwrap();
    assert!(tested.notes[1].contains("hooks"), "{tested:?}");
    let plan = publisher.plan(None).unwrap();
    assert!(plan.problems[0].contains("hooks"), "{plan:?}");
    publisher.go(&plan, Hand::Stop, &mut quiet).unwrap();
    assert!(!ran.exists());

    site.write(".gitattributes", "*.md filter=evil\n");
    site.write("content/index.md", "two");
    for name in [
        "filter.evil.clean",
        "core.sshCommand",
        "credential.helper",
        "credential.https://example.com.helper",
        "remote.origin.receivepack",
        "protocol.ext.allow",
    ] {
        site.git("site", &["config", name, program.to_str().unwrap()]);
        let trouble = site.refusal();
        assert_eq!(trouble.code, "git_programs", "{name}");
        assert!(trouble.text.contains(&name.to_lowercase()), "{trouble}");
        assert_eq!(publisher.test().unwrap_err().code, "git_programs");
        site.git("site", &["config", "--unset", name]);
    }
    // Also by way of another file.
    write(&site.case.at("site/.git/more"), "[core]\nsshCommand = x\n");
    site.git("site", &["config", "include.path", "more"]);
    assert_eq!(site.refusal().code, "git_programs");
    assert!(!ran.exists());
}

#[test]
fn a_repository_that_is_not_ready_is_left_alone() {
    let site = Repository::new();
    let publisher = |way| site.publisher_in("site", Way::from_json(&way).unwrap());
    let code = |way| publisher(way).plan(None).unwrap_err().code;
    assert_eq!(code(json!({ "way": "git", "branch": "other" })), "branch");
    assert_eq!(
        code(json!({ "way": "git", "remote": "other" })),
        "no_remote"
    );
    assert_eq!(
        code(json!({ "way": "git", "remote": "--force" })),
        "no_remote"
    );
    let none = site.publisher_in("home", usual()).test().unwrap_err();
    assert_eq!(none.code, "no_repository");

    site.go();
    write(&site.case.at("home/gitconfig"), "");
    assert_eq!(site.refusal().code, "no_name");
    write(
        &site.case.at("home/gitconfig"),
        "[user]\nname = A\nemail = a@example.com\n",
    );

    site.write("assets/k", "-----BEGIN PRIVATE KEY-----\n");
    assert_eq!(site.refusal().code, "private");
    fs::remove_file(site.case.at("site/assets/k")).unwrap();

    site.git("site", &["clone", "--quiet", "../target", "themes/x"]);
    assert_eq!(site.refusal().code, "git_inside");
    fs::remove_dir_all(site.case.at("site/themes")).unwrap();

    site.write(".gitattributes", "*.png filter=lfs diff=lfs\n");
    assert_eq!(site.refusal().code, "git_lfs");
    fs::remove_file(site.case.at("site/.gitattributes")).unwrap();

    site.git("site", &["config", "branch.main.remote", "origin"]);
    site.git("site", &["config", "branch.main.merge", "refs/heads/live"]);
    assert_eq!(site.refusal().code, "branch");
    site.git("site", &["config", "branch.main.merge", "refs/heads/main"]);

    site.git("site", &["checkout", "--quiet", "--detach"]);
    assert_eq!(site.refusal().code, "git_state");
    site.git("site", &["checkout", "--quiet", "main"]);

    fs::rename(site.case.at("target"), site.case.at("away")).unwrap();
    assert_eq!(site.refusal().code, "no_remote");
}

#[test]
fn the_messages_of_git_get_an_explanation() {
    use crate::publish::git::{explained, without_password};
    for (text, code) in [
        (
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "sign_in",
        ),
        (
            "remote: Invalid username or token.\nfatal: Authentication failed for 'https://a:b@x.org/y'",
            "sign_in",
        ),
        (
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            "sign_in",
        ),
        (
            "fatal: unable to access 'https://x.org/': Could not resolve host: x.org",
            "no_such_host",
        ),
        (
            "Host key verification failed.\nfatal: Could not read from remote repository.",
            "unknown_git_server",
        ),
        (
            "error: failed to push some refs\n!\ta:b\t[rejected] (fetch first)",
            "behind",
        ),
        (
            "!\ta:b\t[remote rejected] (protected branch hook declined)",
            "push_refused",
        ),
        (
            "! [remote rejected] main -> main (refusing to allow an OAuth App to create or update workflow `.github/workflows/pages.yml` without `workflow` scope)",
            "push_refused",
        ),
        (
            "remote: error: GH001: Large files detected.\n! [remote rejected]",
            "push_refused",
        ),
        (
            "xcode-select: note: no developer tools were found",
            "no_program",
        ),
        (
            "fatal: detected dubious ownership in repository at '/x'",
            "git_owner",
        ),
    ] {
        let trouble = explained(text);
        assert_eq!(trouble.code, code, "{text}");
        assert!(!trouble.hint.is_empty());
    }
    let odd = explained("fatal: something with https://ann:secret@x.org/y");
    assert_eq!(odd.text, "Git says: something with https://x.org/y.");
    assert_eq!(
        without_password("git@github.com:a/b.git"),
        "git@github.com:a/b.git"
    );
}
