//! Starting a run and putting one back: `run init`, `run reconcile`,
//! `run rebase`, `run merge` and `run rebuild`.

use std::io::{self, Write};

use ferrule_core::card::board;
use ferrule_core::project;
use ferrule_core::refusal::Refusal;
use ferrule_core::remote::{self, CodeHost, IssueTracker, Item, ItemRef};
use ferrule_core::run::live::{self, LiveRefused};
use ferrule_core::run::merge::{self as core_merge, Merged};
use ferrule_core::run::preflight::{self, Preflight};
use ferrule_core::run::rebase::{self as core_rebase, Rebased};
use ferrule_core::run::{self as core_run, Error, diverged, gate, rebuild};

use crate::commands::board::{create_store, run_on, store};
use crate::commands::run::LiveAction;
use crate::commands::{exit, internal, layout, refuse};

pub(super) fn preflight(out: &mut impl Write) -> io::Result<u8> {
    let config = crate::commands::config()?;
    match preflight::check(&config, &project::main_checkout()) {
        Preflight::Ok { login } => {
            writeln!(out, "preflight=ok gh={login}")?;
            Ok(exit::OK)
        }
        Preflight::Skipped { host } => {
            writeln!(out, "preflight=ok gh=skipped host={host}")?;
            Ok(exit::OK)
        }
        Preflight::LoggedOut => refuse(
            out,
            &Refusal::new("preflight", "gh-login").hint("run gh auth login, then start again"),
        ),
        Preflight::Unknown(d) => refuse(
            out,
            &Refusal::new("preflight", "gh-unknown")
                .detail(&d)
                .hint("check that gh is installed and on PATH, then start again"),
        ),
    }
}

pub(super) fn init(slug: &str, spec: gate::Init<'_>, out: &mut impl Write) -> io::Result<u8> {
    let layout = layout();
    let config = crate::commands::config()?;
    let mut s = create_store()?;
    let tracker = remote::issue_tracker(&config, &layout.root);
    match gate::init(&mut s, &layout, &*tracker, slug, spec, &board::now()) {
        Ok(slice) => {
            write!(out, "init=done slug={slug}")?;
            match slice {
                None => {}
                Some(gate::SliceOf::Epic(e)) => write!(out, " kind=slice epic={e}")?,
                Some(gate::SliceOf::Milestone { number, rank }) => {
                    write!(out, " kind=slice milestone={number} slice={rank}")?;
                }
            }
            writeln!(out)?;
            Ok(exit::OK)
        }
        Err(e) => crate::commands::gate::failed(e, "init", slug, out),
    }
}

pub(super) fn reconcile(slug: &str, local: bool, out: &mut impl Write) -> io::Result<u8> {
    let layout = layout();
    let mut store = store()?;
    let result = match &store {
        Some(s) => s.read(|r| core_run::reconcile(r, &layout, slug)),
        None => Err(Error::Card),
    };
    let mut r = match result {
        Ok(r) => r,
        Err(Error::Card) => return refuse(out, &Refusal::card("reconcile")),
        Err(Error::Sql(e)) => return Err(internal(e)),
        Err(e @ Error::Rejected(_)) => return Err(internal(e)),
    };
    if !local && let Some(s) = store.as_mut() {
        let branch = s
            .read(|r| r.run(&layout, slug).branch())
            .map_err(internal)?
            .unwrap_or_default();
        if !branch.is_empty()
            && !s.read(|r| r.rebased_since_push(slug)).map_err(internal)?
            && let Some(row) = diverged::row(&layout.root, &branch)
        {
            r.differ.push(row);
        }
        let config = crate::commands::config()?;
        match run_on(s, &config, slug, |r| r.reconcile_remote()) {
            Ok(rows) => r.differ.extend(rows),
            Err(e) => r.differ.push(format!("host unreadable: {e}")),
        }
    }
    for d in &r.differ {
        writeln!(out, "differ row={d}")?;
    }
    let next = r.next.as_deref().unwrap_or("none");
    if r.differ.is_empty() {
        writeln!(out, "reconcile=clean next={next}")?;
        Ok(exit::OK)
    } else {
        writeln!(out, "reconcile=differ n={} next={next}", r.differ.len())?;
        Ok(exit::REFUSED)
    }
}

pub(super) fn rebase(slug: &str, onto: Option<&str>, out: &mut impl Write) -> io::Result<u8> {
    let layout = layout();
    let config = crate::commands::config()?;
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("rebase"));
    };
    match core_rebase::rebase(&mut s, &layout, &config, slug, onto, &board::now()) {
        Ok(Ok(r @ Rebased::Conflict { .. })) => {
            writeln!(out, "{r}")?;
            Ok(exit::REFUSED)
        }
        Ok(Ok(r)) => {
            writeln!(out, "{r}")?;
            Ok(exit::OK)
        }
        Ok(Err(r)) => refuse(out, &r.refusal(slug)),
        Err(Error::Card) => refuse(out, &Refusal::card("rebase")),
        Err(Error::Sql(e)) => Err(internal(e)),
        Err(e @ Error::Rejected(_)) => Err(internal(e)),
    }
}

pub(super) fn merge(slug: &str, base: Option<&str>, out: &mut impl Write) -> io::Result<u8> {
    let layout = layout();
    let config = crate::commands::config()?;
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("merge"));
    };
    match core_merge::merge(&mut s, &layout, &config, slug, base, &board::now()) {
        Ok(Ok(r @ Merged::Conflict { .. })) => {
            writeln!(out, "{r}")?;
            Ok(exit::REFUSED)
        }
        Ok(Ok(r)) => {
            writeln!(out, "{r}")?;
            Ok(exit::OK)
        }
        Ok(Err(r)) => refuse(out, &r.refusal(slug)),
        Err(Error::Card) => refuse(out, &Refusal::card("merge")),
        Err(Error::Sql(e)) => Err(internal(e)),
        Err(e @ Error::Rejected(_)) => Err(internal(e)),
    }
}

pub(super) fn live_check(slug: &str, action: LiveAction, out: &mut impl Write) -> io::Result<u8> {
    let Some(mut s) = store()? else {
        return refuse(out, &Refusal::card("live-check"));
    };
    let now = board::now();
    let done = match action {
        LiveAction::Start => live::start(&mut s, slug, &now)
            .map(|r| r.map(|repo| format!("live-check=open repo={repo}"))),
        LiveAction::End => {
            live::end(&mut s, slug, &now).map(|r| r.map(|()| "live-check=closed".to_owned()))
        }
    };
    match done {
        Ok(Ok(line)) => {
            writeln!(out, "{line}")?;
            Ok(exit::OK)
        }
        Ok(Err(LiveRefused::Card)) => refuse(out, &Refusal::card("live-check")),
        Ok(Err(LiveRefused::NoRepo)) => refuse(
            out,
            &Refusal::new("live-check", "no-repo").hint(
                "name the repository at gate 2: ferrule gate approve <slug> gate2 --live-repo <owner/name>",
            ),
        ),
        Ok(Err(LiveRefused::OpenStage { stage })) => refuse(
            out,
            &Refusal::new("live-check", "open-stage")
                .field("stage", format!("s{stage}"))
                .hint(format!("commit and push s{stage} first, then start again")),
        ),
        Err(e) => Err(internal(e)),
    }
}

/// The remote host behind `run rebuild`.
struct Remote {
    host: Box<dyn CodeHost>,
    tracker: Box<dyn IssueTracker>,
    pr: ItemRef,
    issue: ItemRef,
}

/// A missing item is `None`; any other failure is the host's error. `gh`
/// reports a missing item only in its message.
fn found<T>(r: Result<T, remote::Error>) -> Result<Option<T>, String> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(remote::Error::NotFound(_)) => Ok(None),
        Err(remote::Error::Command(m))
            if m.contains("Could not resolve to") || m.to_lowercase().contains("not found") =>
        {
            Ok(None)
        }
        Err(e) => Err(e.to_string()),
    }
}

impl rebuild::Source for Remote {
    fn pr(&self) -> Result<Option<Item>, String> {
        found(self.host.view(&self.pr))
    }

    fn branch(&self) -> Result<Option<String>, String> {
        found(self.host.branch(&self.pr))
    }

    fn issue(&self) -> Result<Option<Item>, String> {
        found(self.tracker.view(&self.issue))
    }
}

pub(super) fn rebuild(issue: &ItemRef, pr: &ItemRef, out: &mut impl Write) -> io::Result<u8> {
    let layout = layout();
    let config = crate::commands::config()?;
    let main = config.main_branch.clone();
    let source = Remote {
        host: remote::code_host(&config, &layout.root),
        tracker: remote::issue_tracker(&config, &layout.root),
        pr: pr.clone(),
        issue: issue.clone(),
    };
    let mut s = create_store()?;
    let (issue, pr) = (issue.to_string(), pr.to_string());
    match rebuild::rebuild(&mut s, &layout, &main, &issue, &pr, &source, &board::now()) {
        Ok((slug, n, next)) => {
            writeln!(
                out,
                "rebuild=done slug={slug} stages={n} next={}",
                next.as_deref().unwrap_or("none")
            )?;
            Ok(exit::OK)
        }
        Err(rebuild::Error::Refused(r)) => refuse(out, &r.refusal()),
        Err(rebuild::Error::Sql(e)) => Err(internal(e)),
        Err(rebuild::Error::Board(e)) => Err(internal(e)),
        Err(rebuild::Error::Io(e)) => Err(e),
    }
}
