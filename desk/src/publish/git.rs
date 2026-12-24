//! Commits what changed in the site's folder, and pushes it, by the `git` of the system.
//!
//! The folder may come from somebody else, with settings that start programs. So hooks
//! never run, and a repository whose own settings name a program is refused. What the
//! person has set for themselves counts as always.
//!
//! The commit is made from an index of its own. So it has just what the plan showed, and
//! only the site's folder, whatever else is staged. Nothing is ever forced, and only the
//! branch that is checked out is pushed, to the one of the same name.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use sha2::{Digest, Sha256};

use super::list::List;
use super::plan::is_key;
use super::{
    Done, Plan, Progress, Publisher, Tested, Trouble, Way, hex, make_private, not_started,
    old_plan, program, setting, some_of,
};

const PAGES: &str = ".github/workflows/pages.yml";
const PAGES_TEXT: &str = include_str!("../../../docs/github-pages.yml");

/// Which lead `git` elsewhere, if the app was started from a hook or a script.
const NOT_OURS: [&str; 9] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CONFIG_PARAMETERS",
];

pub(super) struct Git<'a> {
    pub(super) of: &'a Publisher,
}

/// How the repository is.
struct State {
    /// The way from its top to the site, with a `/` at the end, or empty.
    prefix: String,
    top: PathBuf,
    branch: String,
    remote: String,
    /// Where the remote is, without a password.
    address: String,
    /// The last commit here, if there is one.
    head: Option<String>,
    has_hooks: bool,
}

impl Git<'_> {
    fn command(&self) -> Command {
        let mut git = program("git", &self.of.tools);
        for name in NOT_OURS {
            git.env_remove(name);
        }
        let hooks = self.of.own.join("no-hooks");
        git.current_dir(&self.of.site)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LITERAL_PATHSPECS", "0")
            .arg("-c")
            .arg(format!("core.hooksPath={}", hooks.display()))
            .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
            .args([
                "-c",
                "user.useConfigOnly=true",
                "-c",
                "advice.pushFetchFirst=false",
            ]);
        git
    }

    fn output(&self, git: &mut Command, input: Option<&str>) -> Result<Output, Trouble> {
        git.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        git.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = git.spawn().map_err(|e| not_started("git", &e))?;
        if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
            // If it ends before it reads this, its message says why.
            let _ = pipe.write_all(input.as_bytes());
        }
        child.wait_with_output().map_err(|e| not_started("git", &e))
    }

    /// What `git` prints, without the end of the line. `None` if it says no.
    fn asks(&self, args: &[&str]) -> Result<Option<String>, Trouble> {
        let output = self.output(self.command().args(args), None)?;
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(output
            .status
            .success()
            .then(|| text.trim_end_matches(['\n', '\r']).to_owned()))
    }

    fn does(&self, git: &mut Command, input: Option<&str>) -> Result<String, Trouble> {
        let output = self.output(git, input)?;
        if !output.status.success() {
            return Err(explained(&String::from_utf8_lossy(&output.stderr)));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn run(&self, args: &[&str]) -> Result<String, Trouble> {
        self.does(self.command().args(args), None)
    }

    fn state(&self) -> Result<State, Trouble> {
        let Way::Git { remote, branch, .. } = &self.of.way else {
            return Err(setting("Git isn't the way of publishing."));
        };
        let own = |e| Trouble::of_file("use the app's folder", &e);
        make_private(&self.of.own.join("no-hooks")).map_err(own)?;
        let prefix = self.run(&["rev-parse", "--show-prefix"])?;
        let prefix = prefix.trim_end_matches(['\n', '\r']).to_owned();
        let top = self.run(&["rev-parse", "--show-toplevel"])?;
        let top = PathBuf::from(top.trim_end_matches(['\n', '\r']));
        self.refuse_programs(&top)?;

        let stop = |what: &str| {
            Trouble::new(
                "git_state",
                format!("The repository is in the middle of {what}."),
                "Finish that with git first, then publish.",
            )
        };
        for (name, what) in [
            ("MERGE_HEAD", "a merge"),
            ("CHERRY_PICK_HEAD", "a cherry-pick"),
            ("REVERT_HEAD", "a revert"),
        ] {
            if self
                .asks(&["rev-parse", "--quiet", "--verify", name])?
                .is_some()
            {
                return Err(stop(what));
            }
        }
        let Some(current) = self.asks(&["symbolic-ref", "--quiet", "--short", "HEAD"])? else {
            return Err(stop("something: no branch is checked out"));
        };
        if let Some(branch) = branch
            && *branch != current
        {
            return Err(Trouble::new(
                "branch",
                format!(
                    "The branch {current} is checked out, but the site is published from {branch}."
                ),
                format!(
                    "Change to it with: git switch {branch}. Or change the branch in the settings."
                ),
            ));
        }
        let usual = self.asks(&["config", &format!("branch.{current}.remote")])?;
        let remote = remote.clone().or(usual).unwrap_or("origin".into());
        let remotes = self.run(&["remote"])?;
        if remote.starts_with('-') || !remotes.lines().any(|name| name == remote) {
            return Err(Trouble::new(
                "no_remote",
                format!(
                    "The repository has no remote with the name {remote}, so there is nowhere to push to."
                ),
                "Make an empty repository at GitHub or elsewhere. It then shows the two lines that \
                 connect this one: git remote add, and git push.",
            ));
        }
        if let Some(above) = self.asks(&["config", &format!("branch.{current}.merge")])?
            && above != format!("refs/heads/{current}")
            && usual_is(
                &remote,
                self.asks(&["config", &format!("branch.{current}.remote")])?,
            )
        {
            return Err(Trouble::new(
                "branch",
                format!("The branch {current} belongs to another one on the remote: {above}."),
                "The app only pushes to a branch of the same name. Push this one with git yourself.",
            ));
        }
        let address = self.run(&["remote", "get-url", "--push", &remote])?;
        let head = self.asks(&["rev-parse", "--quiet", "--verify", "HEAD^{commit}"])?;
        let hooks = self.run(&["rev-parse", "--git-common-dir"])?;
        let hooks = self.of.site.join(hooks.trim_end()).join("hooks");
        let hooks = fs::read_dir(hooks).into_iter().flatten().flatten();
        let has_hooks = hooks
            .map(|hook| hook.file_name().to_string_lossy().into_owned())
            .any(|name| !name.ends_with(".sample") && !name.starts_with('.'));
        Ok(State {
            prefix,
            top,
            branch: current,
            remote,
            address: without_password(address.trim()),
            head,
            has_hooks,
        })
    }

    /// Settings that come with the repository, and not from the person, can start any
    /// program. The usual ones have none of these.
    fn refuse_programs(&self, top: &Path) -> Result<(), Trouble> {
        let all = self.run(&["config", "--includes", "--show-scope", "--null", "--list"])?;
        let mut parts = all.split('\0');
        while let (Some(scope), Some(line)) = (parts.next(), parts.next()) {
            if !["local", "worktree"].contains(&scope) {
                continue;
            }
            let (name, value) = line.split_once('\n').unwrap_or((line, ""));
            let name = name.to_lowercase();
            let section = name.split('.').next().unwrap_or("");
            let last = name.rsplit('.').next().unwrap_or("");
            let is_program = match section {
                "core" => ["sshcommand", "askpass", "gitproxy", "worktree"].contains(&last),
                "credential" => last == "helper" && !value.is_empty(),
                "filter" => ["clean", "smudge", "process"].contains(&last),
                "gpg" => last == "program" || last == "defaultkeycommand",
                "remote" => ["uploadpack", "receivepack", "vcs", "proxy"].contains(&last),
                "protocol" => last == "allow",
                _ => false,
            };
            if is_program {
                return Err(Trouble::new(
                    "git_programs",
                    format!(
                        "The settings of this repository can start another program, by {name}. So the app leaves it alone."
                    ),
                    "If you made this setting yourself, move it to your own settings with git config \
                     --global. If not, ask where the folder comes from.",
                ));
            }
            if name == "core.sparsecheckout" && value != "false" {
                return Err(Trouble::new(
                    "git_state",
                    "Only a part of the repository is checked out, so the rest would look deleted.",
                    "Check all of it out with: git sparse-checkout disable. Or publish with git \
                     yourself.",
                ));
            }
        }
        for folder in [top, &self.of.site] {
            let text = fs::read(folder.join(".gitattributes")).unwrap_or_default();
            if String::from_utf8_lossy(&text).contains("filter=lfs") {
                return Err(Trouble::new(
                    "git_lfs",
                    "This repository keeps large files with Git LFS, which the app can't push.",
                    "Commit and push with git yourself.",
                ));
            }
        }
        Ok(())
    }

    /// A command that goes to the remote. `ssh` must not ask in the terminal that the app
    /// was started from.
    fn remote_command(&self) -> Result<Command, Trouble> {
        let mut git = self.command();
        let is_set = std::env::var_os("GIT_SSH_COMMAND").is_some()
            || std::env::var_os("GIT_SSH").is_some()
            || self.asks(&["config", "core.sshCommand"])?.is_some();
        if !is_set {
            git.env(
                "GIT_SSH_COMMAND",
                "ssh -o BatchMode=yes -o ConnectTimeout=15",
            );
        }
        Ok(git)
    }

    /// The commit that the branch has on the remote. Stops if it isn't in the one here.
    fn remote_head(&self, state: &State) -> Result<Option<String>, Trouble> {
        let name = format!("refs/heads/{}", state.branch);
        let mut git = self.remote_command()?;
        git.args(["ls-remote", "--", &state.remote, &name]);
        let found = self.does(&mut git, None)?;
        let found = found.lines().filter_map(|line| line.split_once('\t'));
        let Some((commit, _)) = found.into_iter().find(|(_, found)| *found == name) else {
            return Ok(None);
        };
        let is_known = self.asks(&["cat-file", "-e", &format!("{commit}^{{commit}}")])?;
        let is_in = match (&state.head, is_known) {
            (Some(head), Some(_)) => self
                .asks(&["merge-base", "--is-ancestor", commit, head])?
                .is_some(),
            _ => false,
        };
        match is_in {
            true => Ok(Some(commit.to_owned())),
            false => Err(behind()),
        }
    }

    pub(super) fn test(&self) -> Result<Tested, Trouble> {
        let state = self.state()?;
        self.run(&["var", "GIT_COMMITTER_IDENT"])?;
        self.remote_head(&state)?;
        if let Some(head) = &state.head {
            // It signs in as for a push, and sends nothing.
            self.push(&state, head, true)?;
        }
        let mut notes = vec![
            "If the repository is public, everybody can read your drafts and settings in it too."
                .to_owned(),
        ];
        notes.extend(about_hooks(&state));
        Ok(Tested {
            text: format!(
                "Git can push the branch {} to {}.",
                state.branch, state.address
            ),
            notes,
        })
    }

    fn push(&self, state: &State, commit: &str, is_test: bool) -> Result<(), Trouble> {
        let mut git = self.remote_command()?;
        git.args(["push", "--porcelain", "--no-verify", "--no-follow-tags"]);
        git.arg("--recurse-submodules=no");
        if is_test {
            git.arg("--dry-run");
        }
        git.args([
            "--",
            &state.remote,
            &format!("{commit}:refs/heads/{}", state.branch),
        ]);
        let output = self.output(&mut git, None)?;
        if output.status.success() {
            return Ok(());
        }
        // Why a branch is refused is in what it prints, not in the messages.
        let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
        let printed = String::from_utf8_lossy(&output.stdout);
        text.extend(
            printed
                .lines()
                .filter(|line| line.starts_with('!'))
                .map(|l| format!("\n{l}")),
        );
        Err(explained(&text))
    }

    /// The tree that the next commit would have.
    fn tree(&self, state: &State) -> Result<String, Trouble> {
        let index = self.of.own.join(format!("index-{}", std::process::id()));
        let _ = fs::remove_file(&index);
        let with_index = |args: &[&str]| {
            let mut git = self.command();
            git.env("GIT_INDEX_FILE", &index).args(args);
            self.does(&mut git, None)
        };
        let make = || {
            if let Some(head) = &state.head {
                with_index(&["read-tree", head])?;
            }
            with_index(&["add", "--all", "--", "."])?;
            // The app's own file is outside the site, if the site is in a folder.
            let pages = fs::read_to_string(state.top.join(PAGES)).unwrap_or_default();
            let is_ours = [true, false]
                .iter()
                .any(|daily| pages == pages_text(state, *daily));
            if is_ours && !state.prefix.is_empty() {
                with_index(&["add", "--", &format!(":(top,literal){PAGES}")])?;
            }
            with_index(&["write-tree"])
        };
        let tree = make();
        let _ = fs::remove_file(&index);
        Ok(tree?.trim().to_owned())
    }

    pub(super) fn plan(&self) -> Result<Plan, Trouble> {
        let state = self.state()?;
        self.run(&["var", "GIT_COMMITTER_IDENT"])?;
        let there = self.remote_head(&state)?;
        let tree = self.tree(&state)?;
        self.plan_of(&state, there.as_deref(), &tree)
    }

    fn plan_of(&self, state: &State, there: Option<&str>, tree: &str) -> Result<Plan, Trouble> {
        let old = match &state.head {
            Some(head) => format!("{head}^{{tree}}"),
            None => self
                .does(
                    self.command()
                        .args(["hash-object", "-t", "tree", "--stdin"]),
                    Some(""),
                )?
                .trim()
                .to_owned(),
        };
        let changes = self.run(&["diff-tree", "-r", "--raw", "--no-renames", "-z", &old, tree])?;
        let mut plan = Plan::of(self.of.target());
        let mut parts = changes.split('\0');
        while let (Some(about), Some(path)) = (parts.next(), parts.next()) {
            // Such as `:000000 100644 0000 1234 A`.
            let words: Vec<&str> = about.split(' ').collect();
            let place = state.top.join(path);
            if words.get(1) == Some(&"160000") {
                return Err(Trouble::new(
                    "git_inside",
                    format!(
                        "{path} is a Git repository of its own, so its files wouldn't go along."
                    ),
                    "Remove the hidden folder .git in it, if you don't need its history.",
                ));
            }
            let name = path.rsplit('/').next().unwrap_or(path);
            if words.last() != Some(&"D")
                && place.is_file()
                && is_key(&place, name).unwrap_or(false)
            {
                return Err(Trouble::new(
                    "private",
                    format!(
                        "{path} looks like a private key, and would be in the repository for ever."
                    ),
                    "Move it out of the site's folder.",
                ));
            }
            match words.last() {
                Some(&"A") => plan.new.push(path.to_owned()),
                Some(&"D") => plan.removed.push(path.to_owned()),
                _ => plan.changed.push(path.to_owned()),
            }
            if words.last() != Some(&"D") {
                plan.bytes += fs::metadata(&place).map_or(0, |about| about.len());
            }
        }
        if let Some(head) = &state.head {
            let range = there.map_or(head.clone(), |there| format!("{there}..{head}"));
            let count = self.run(&["rev-list", "--count", &range])?;
            plan.waiting = count.trim().parse().unwrap_or(0);
        }
        let is_draft = |path: &&String| {
            path.ends_with(".md") && path.split('/').any(|name| name.starts_with('_'))
        };
        let drafts = plan.new.iter().chain(&plan.changed).filter(is_draft);
        let drafts: Vec<String> = drafts.cloned().collect();
        if !drafts.is_empty() {
            plan.problems.push(format!(
                "Drafts are in the repository too. If it is public, everybody can read them there: {}",
                some_of(&drafts)
            ));
        }
        plan.problems.extend(about_hooks(state));
        let mut hash = Sha256::new();
        let parts = [&*state.branch, &state.remote, &state.address, tree];
        for part in parts
            .iter()
            .chain(&[state.head.as_deref().unwrap_or(""), there.unwrap_or("")])
        {
            hash.update(part);
            hash.update("\n");
        }
        plan.id = hex(hash.finalize())[..32].to_owned();
        Ok(plan)
    }

    pub(super) fn go(
        &self,
        plan: &Plan,
        list: &mut List,
        step: &mut dyn FnMut(&Progress),
    ) -> Result<Done, Trouble> {
        let state = self.state()?;
        let there = self.remote_head(&state)?;
        let tree = self.tree(&state)?;
        if self.plan_of(&state, there.as_deref(), &tree)?.id != plan.id {
            return Err(old_plan("The site or the repository has changed just now."));
        }
        let mut tell = |name, done| {
            step(&Progress {
                step: name,
                done,
                of: 2,
                file: String::new(),
            });
        };
        let count = plan.new.len() + plan.changed.len() + plan.removed.len();
        let mut head = state.head.clone();
        if count > 0 {
            tell("committing", 0);
            head = Some(self.commit(&state, plan, &tree)?);
        }
        tell("pushing", 1);
        if let Some(head) = head.as_ref().filter(|head| there.as_ref() != Some(head)) {
            self.push(&state, head, false)?;
        }
        tell("pushing", 2);
        list.finish(&plan.sources)?;
        Ok(Done {
            sent: plan.new.len() + plan.changed.len(),
            removed: plan.removed.len(),
            kept: 0,
            text: match count + plan.waiting {
                0 => "There was nothing to do. All is as it should be.".into(),
                _ => format!("Pushed the branch {} to {}.", state.branch, state.address),
            },
        })
    }

    fn commit(&self, state: &State, plan: &Plan, tree: &str) -> Result<String, Trouble> {
        let lock = self.run(&["rev-parse", "--git-path", "index.lock"])?;
        if self.of.site.join(lock.trim_end()).exists() {
            return Err(Trouble::new(
                "git_state",
                "Another git is at work in this repository, or one broke off.",
                "Wait until it is over. If none is running, remove the file index.lock in the \
                 folder .git.",
            ));
        }
        let message = match &self.of.way {
            Way::Git {
                message: Some(message),
                ..
            } => message.clone(),
            _ => {
                let parts = [
                    (&plan.new, "new"),
                    (&plan.changed, "changed"),
                    (&plan.removed, "removed"),
                ];
                let parts = parts.iter().filter(|(files, _)| !files.is_empty());
                let parts: Vec<String> = parts
                    .map(|(files, what)| format!("{} {what}", files.len()))
                    .collect();
                format!("Publish the site: {}", parts.join(", "))
            }
        };
        let mut git = self.command();
        git.args(["commit-tree", tree]);
        if let Some(head) = &state.head {
            git.args(["-p", head]);
        }
        let commit = self
            .does(&mut git, Some(&(message + "\n")))?
            .trim()
            .to_owned();
        // Only if nobody else has made a commit since.
        let nothing = "0".repeat(commit.len());
        let old = state.head.as_deref().unwrap_or(&nothing);
        let name = format!("refs/heads/{}", state.branch);
        self.run(&[
            "update-ref",
            "-m",
            "commit: published by the app",
            &name,
            &commit,
            old,
        ])?;
        // So that `git status` knows these files. What is staged elsewhere stays.
        let mut paths = vec!["."];
        let pages = format!(":(top,literal){PAGES}");
        if !state.prefix.is_empty()
            && plan
                .new
                .iter()
                .chain(&plan.changed)
                .any(|path| path == PAGES)
        {
            paths.push(&pages);
        }
        let mut git = self.command();
        self.does(git.args(["reset", "--quiet", "--"]).args(paths), None)?;
        Ok(commit)
    }

    pub(super) fn add_pages_file(&self, daily: bool) -> Result<PathBuf, Trouble> {
        let state = self.state()?;
        let place = state.top.join(PAGES);
        let trouble = |e| Trouble::of_file(&format!("write {PAGES}"), &e);
        fs::create_dir_all(place.parent().unwrap_or(&state.top)).map_err(trouble)?;
        let mut file = match fs::File::create_new(&place) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(Trouble::new(
                    "exists",
                    format!("The file {PAGES} is there already, and stays as it is."),
                    "If you want the one of Alola, rename or remove it first.",
                ));
            }
            file => file.map_err(trouble)?,
        };
        file.write_all(pages_text(&state, daily).as_bytes())
            .map_err(trouble)?;
        Ok(place)
    }
}

fn usual_is(remote: &str, usual: Option<String>) -> bool {
    usual.as_deref() == Some(remote)
}

/// The workflow of the documentation, for this repository.
fn pages_text(state: &State, daily: bool) -> String {
    // Text in JSON is text in YAML too.
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    let mut text = PAGES_TEXT.replace(
        "branches: [main]",
        &format!("branches: [{}]", quoted(&state.branch)),
    );
    let folder = state.prefix.trim_end_matches('/');
    if !folder.is_empty() {
        text = text.replace("SITE: .\n", &format!("SITE: {}\n", quoted(folder)));
    }
    if daily {
        text = text
            .replace("  # Take out the # of both lines.\n", "")
            .replace("  # schedule:\n  #   - cron:", "  schedule:\n    - cron:");
    }
    text
}

fn about_hooks(state: &State) -> Option<String> {
    state.has_hooks.then(|| {
        "This repository has hooks, which are programs that git starts. The app doesn't run them."
            .to_owned()
    })
}

/// An address such as `https://name:password@example.com/x` without what is before the `@`.
pub(super) fn without_password(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_owned();
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    format!("{scheme}://{host}/{path}")
}

fn behind() -> Trouble {
    Trouble::new(
        "behind",
        "The remote has commits that aren't on this computer.",
        "Get them first, in a terminal in the site's folder: git pull. The app never writes over \
         them.",
    )
}

pub(super) fn explained(errors: &str) -> Trouble {
    let has = |part: &str| errors.to_lowercase().contains(part);
    // The line that says it, without what `git` puts before it. That of a branch, such as
    // `!  main:main  [remote rejected] (why)`, says the most.
    let find = |start: &str| errors.lines().find(|line| line.starts_with(start));
    let line = find("!").or(find("fatal: ")).or(find("error: "));
    let line = line.or(errors.lines().rev().find(|line| !line.trim().is_empty()));
    let line = line.unwrap_or("it gave no reason");
    let line = match line.strip_prefix('!').and_then(|line| line.split_once('(')) {
        Some((_, why)) => why.trim_end().trim_end_matches(')'),
        None => line
            .trim_start_matches("fatal: ")
            .trim_start_matches("error: "),
    };
    let line = line.trim_end_matches('.');
    let words = line.split(' ').map(without_password);
    let line = words.collect::<Vec<_>>().join(" ");
    fn new(code: &'static str, text: impl Into<String>, hint: &str) -> Trouble {
        Trouble::new(code, text, hint)
    }
    if has("xcode-select") || has("no developer tools") {
        return not_started("git", &std::io::ErrorKind::NotFound.into());
    }
    if has("not a git repository") {
        return new(
            "no_repository",
            "The site's folder isn't a Git repository.",
            "Make one in a terminal in this folder: git init. Or choose another way of publishing.",
        );
    }
    if has("dubious ownership") {
        return new(
            "git_owner",
            "The repository belongs to another user of this computer, so git doesn't use it.",
            "Copy the site into a folder of your own.",
        );
    }
    if has("must be run in a work tree") {
        return new(
            "no_repository",
            "This folder is the inside of a Git repository, not its files.",
            "Open the folder that has the files of the site.",
        );
    }
    if has("tell me who you are")
        || has("no email was given")
        || has("no name was given")
        || has("empty ident")
        || has("auto-detection is disabled")
    {
        return new(
            "no_name",
            "Git doesn't know who you are, and writes that into each commit.",
            "Enter both in a terminal: git config --global user.name \"Your name\", and git config \
             --global user.email you@example.com. In a public repository everybody can read them.",
        );
    }
    if has("without `workflow` scope") || has("without 'workflow' scope") || has("`workflow`") {
        return new(
            "push_refused",
            "GitHub doesn't let this sign-in change the file that puts the site online.",
            "Sign in to GitHub once more with the right \"workflow\", such as by: gh auth refresh \
             -s workflow.",
        );
    }
    if has("exceeds github's file size limit") || has("gh001") {
        return new(
            "push_refused",
            "GitHub refused the push, as a file is larger than 100 MB.",
            "The file is in a commit now, so removing it isn't enough. Undo that commit with git, \
             make the file smaller, and publish again.",
        );
    }
    if has("[remote rejected]") || has("protected branch") || has("gh006") {
        return new(
            "push_refused",
            format!("The other side refused the push: {line}."),
            "It has a rule for this branch. Change the rule there, or ask who looks after it. Your \
             commit is safe on this computer.",
        );
    }
    if has("[rejected]") || has("non-fast-forward") || has("fetch first") {
        return behind();
    }
    if has("host key verification failed") {
        return new(
            NEW_SERVER_FOR_GIT,
            "Your computer doesn't know this Git server yet, or its key has changed.",
            "Connect once in a terminal with: git ls-remote. Compare the fingerprint that it shows \
             with the one on the server's website.",
        );
    }
    if has("could not resolve host") {
        return new(
            "no_such_host",
            "The Git server can't be found.",
            "Check your connection to the internet, and the address of the remote.",
        );
    }
    if has("connection refused")
        || has("timed out")
        || has("unable to connect")
        || has("failed to connect")
    {
        return new(
            "no_answer",
            "The Git server doesn't answer.",
            "Check your connection to the internet, then try again.",
        );
    }
    if has("authentication failed")
        || has("could not read username")
        || has("could not read password")
        || has("permission denied (")
        || has("terminal prompts disabled")
        || has("error: 403")
    {
        return new(
            "sign_in",
            "The Git server didn't let you in.",
            "Sign in once outside the app, such as with gh auth login for GitHub, or by one git push \
             in a terminal. The app never asks for a password.",
        );
    }
    if has("repository not found")
        || has("does not appear to be a git repository")
        || has("does not exist")
    {
        return new(
            "no_remote",
            "The remote isn't there, or you aren't allowed to see it.",
            "Check its address with: git remote -v.",
        );
    }
    if has("no space left") {
        return new(
            "disk_full",
            "The disk is full.",
            "Make some room, then publish again.",
        );
    }
    new(
        "git",
        format!("Git says: {line}."),
        "Try the same in a terminal, where it says more.",
    )
}

const NEW_SERVER_FOR_GIT: &str = "unknown_git_server";
