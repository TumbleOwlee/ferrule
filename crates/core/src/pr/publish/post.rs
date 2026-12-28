//! The issues a run files and the comments it posts: the tracking issue,
//! slice, split-off and follow-up issues, and issue comments. The tracker's
//! [`IssueFiling`] does the filing. This module keeps the card's record of it.

use crate::artifacts::{Artifact, Slice};
use crate::card::entry::Entry;
use crate::run::record::RunKind;

use crate::artifacts;
use crate::issue::filing::{self, Draft, EpicDraft, EpicId, IssueFiling, Purpose};

use super::{Action, Commented, Error, ItemRef, Run, Target, attribution, body, remote};

/// What a post filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filed {
    /// An issue, and what happened to it.
    Issue(ItemRef, Action),
    /// An epic, and what happened to it.
    Epic(EpicId, Action),
    /// A comment on the tracking issue.
    Comment(Commented),
}

impl Run<'_> {
    /// Posts `target`, `reuse` naming an issue to file it into. What was
    /// filed and what happened.
    ///
    /// # Errors
    /// No card for the run, a missing artifact or a host failure.
    pub fn post(&mut self, target: Target, reuse: Option<ItemRef>) -> Result<Filed, Error> {
        if !self.run.read(|r| r.exists())? {
            return Err(Error::Card);
        }
        let (n, action) = match target {
            Target::Run if self.run.read(|r| r.kind())? == RunKind::Epic => {
                return self.file_epic(reuse.as_ref());
            }
            Target::Run => self.file_run(reuse)?,
            Target::Slice(n) => self.file_slice(n)?,
            Target::Split => self.file_split()?,
            Target::FollowUp(k) => self.file_follow_up(k)?,
            Target::Comment => return self.comment().map(Filed::Comment),
        };
        Ok(Filed::Issue(n, action))
    }

    /// The run's tracking issue: `reuse`, or an epic's recorded one, gets
    /// the run's text. A recorded one of another run is left alone.
    ///
    /// # Errors
    /// A missing artifact or a host failure.
    pub fn file_run(&mut self, reuse: Option<ItemRef>) -> Result<(ItemRef, Action), Error> {
        let hosts = self.hosts;
        let filing = hosts.tracker.filing();
        let text = self.body(None, &*filing)?;
        let current = self.run.read(|r| r.issue())?;
        let is_epic = self.run.read(|r| r.kind())? == RunKind::Epic;
        let rewrite = reuse.or_else(|| current.clone().filter(|_| is_epic));
        let (n, action) = match current {
            Some(n) if rewrite.is_none() => (n, Action::Recorded),
            _ => filing.file(&Draft {
                text: &text,
                labels: &self.run_labels(),
                purpose: Purpose::Run {
                    rewrite: rewrite.as_ref(),
                },
            })?,
        };
        self.run.set("issue", &n.to_string())?;
        Ok((n, action))
    }

    /// The epic of an epic run, and the issue it replaces.
    fn file_epic(&mut self, reuse: Option<&ItemRef>) -> Result<Filed, Error> {
        let hosts = self.hosts;
        let filing = hosts.tracker.filing();
        let text = self.body(None, &*filing)?;
        let epic = self.epic()?;
        let issue = self.run.read(|r| r.issue())?;
        let named = remote::refs(self.run.read(|r| r.text("named-issue"))?.as_deref())
            .into_iter()
            .next();
        let draft = EpicDraft {
            text: &text,
            epic: epic.as_ref(),
            issue: issue.as_ref(),
            reuse,
            named: named.as_ref(),
        };
        let (id, action) = filing.file_epic(&draft)?;
        self.run.set(id.key, &id.id.to_string())?;
        if let Some(i) = filing.retire(&draft, &id)? {
            self.run.set("issue", &i.to_string())?;
        }
        Ok(Filed::Epic(id, action))
    }

    /// The body of the run's issue or of slice `slice`'s, as the tracker
    /// words it.
    fn body(&self, slice: Option<u32>, filing: &dyn IssueFiling) -> Result<String, Error> {
        let metadata = filing.metadata();
        Ok(self
            .run
            .read(|r| body::issue(r.reader(), self.run.layout, self.run.slug, slice, metadata))?)
    }

    /// The epic the card records.
    fn epic(&self) -> rusqlite::Result<Option<EpicId>> {
        self.run.read(|r| r.epic())
    }

    /// The epic of a slice run.
    fn slice_run_epic(&self) -> rusqlite::Result<Option<EpicId>> {
        if self.run.read(|r| r.kind())? != RunKind::Slice {
            return Ok(None);
        }
        self.epic()
    }

    /// follow-up-k.md, filed once: a `posted=follow-up k=<k>` names the
    /// issue it became.
    fn file_follow_up(&mut self, k: u32) -> Result<(ItemRef, Action), Error> {
        let hosts = self.hosts;
        let filing = hosts.tracker.filing();
        let issue = self.issue()?;
        if let Some(n) = self
            .posted("follow-up")?
            .into_iter()
            .find_map(|(n, _, kk)| if kk == Some(k) { n } else { None })
        {
            let draft = Draft {
                text: "",
                labels: &[],
                purpose: Purpose::FollowUp {
                    of: &issue,
                    slice_run: false,
                },
            };
            filing.link(&draft, &n, self.run.now)?;
            return Ok((n, Action::Recorded));
        }
        let text = self.artifact(Artifact::FollowUp(k))?;
        let labels = self.draft_labels(artifacts::draft(&text).areas.as_deref());
        let draft = Draft {
            text: &text,
            labels: &labels,
            purpose: Purpose::FollowUp {
                of: &issue,
                slice_run: self.run.read(|r| r.kind())? == RunKind::Slice,
            },
        };
        let (n, action) = filing.file(&draft)?;
        self.run.log(&filed_follow_up(&n, k))?;
        filing.link(&draft, &n, self.run.now)?;
        Ok((n, action))
    }

    /// issue-comment.md on the tracking issue and a slice's epic, each
    /// target once per text: a `posted=comment issue=<n> sum=<hash>`
    /// marks one done, so a rerun after a failure posts only the rest. An
    /// epic that takes the kept change into its text gets no comment: the
    /// change is written first, so a missing, unreadable or stale one
    /// refuses before any write. The issue is labelled last.
    ///
    /// # Errors
    /// `Missing` (milestone-change.md absent or unreadable on a slice run in
    /// a milestone), `MilestoneStale`, a host failure. Each before any write
    /// when raised by the epic step.
    fn comment(&mut self) -> Result<Commented, Error> {
        let hosts = self.hosts;
        let filing = hosts.tracker.filing();
        let issue = self.issue()?;
        let text = self.artifact(Artifact::IssueComment)?;
        let text = attribution::strip(&text).unwrap_or(text);
        let sum = crate::install::hash(&text);
        let mut targets = vec![issue.clone()];
        let mut amended = None;
        if let Some(epic) = self.slice_run_epic()? {
            let change = self.artifact(Artifact::MilestoneChange).ok();
            match filing.amend_epic(&epic, change.as_deref(), self.run.now) {
                Ok(Some(done)) => amended = Some(done),
                Ok(None) => targets.push(epic.id),
                Err(filing::Error::NoEpic) => {}
                Err(filing::Error::NoChange) => {
                    return Err(Error::Missing(
                        self.run
                            .layout
                            .run(self.run.slug)
                            .path(Artifact::MilestoneChange),
                    ));
                }
                Err(e) => return Err(e.into()),
            }
        }
        let done = self.posted("comment")?;
        // The sum rides along hidden, so a comment posted before a crash kept
        // its `posted=` line is found on the issue rather than posted again.
        let marker = format!("<!-- ferrule:comment sum={sum} -->");
        let body = format!("{}\n\n{marker}\n", text.trim_end());
        let mut action = Action::Recorded;
        for t in targets {
            if done
                .iter()
                .any(|(n, s, _)| n.as_ref() == Some(&t) && s.as_deref() == Some(sum.as_str()))
            {
                continue;
            }
            let on_issue = hosts
                .tracker
                .view(&t)?
                .comments
                .iter()
                .any(|c| c.body.contains(&marker));
            if !on_issue {
                hosts.tracker.comment(&t, &body)?;
            }
            self.run.log(&Entry::Posted {
                what: "comment",
                issue: t.clone(),
                sum: Some(sum.clone()),
                k: None,
            })?;
            action = Action::Commented;
        }
        filing.label(&issue, &self.run_labels())?;
        Ok(Commented {
            issue,
            action,
            epic: amended,
        })
    }

    /// The labels of `areas`, or of the brief's when it names none.
    fn draft_labels(&self, areas: Option<&[String]>) -> Vec<String> {
        match areas {
            Some(a) if !a.is_empty() => {
                artifacts::area_labels(&self.run.layout.root.join("docs").join("specs"), a)
            }
            _ => self.run_labels(),
        }
    }

    /// The labels of the specs areas the brief names.
    fn run_labels(&self) -> Vec<String> {
        artifacts::area_labels(
            &self.run.layout.root.join("docs").join("specs"),
            &self.run.layout.run(self.run.slug).brief_areas(),
        )
    }

    /// Slice `n` of slices.md. One it no longer holds depends on nothing.
    fn slice(&self, n: u32) -> Result<Slice, std::path::PathBuf> {
        let all = self.run.layout.run(self.run.slug).slices()?;
        Ok(all.into_iter().find(|s| s.n == n).unwrap_or_else(|| Slice {
            n,
            title: String::new(),
            fields: Vec::new(),
        }))
    }

    fn file_slice(&mut self, slice: u32) -> Result<(ItemRef, Action), Error> {
        let Some(at) = (slice as usize).checked_sub(1) else {
            return Err(Error::Body(body::Error::NoSlice(slice)));
        };
        let hosts = self.hosts;
        let filing = hosts.tracker.filing();
        let mut slots = remote::slots(self.run.read(|r| r.text("slices"))?.as_deref());
        let epic = self.epic()?;
        if let Some(Some(n)) = slots.get(at) {
            let this = self.slice(slice).ok();
            let draft = Draft {
                text: "",
                labels: &[],
                purpose: Purpose::Slice {
                    slice: this.as_ref(),
                    filed: &slots,
                    epic: epic.as_ref(),
                },
            };
            filing.link(&draft, n, self.run.now).map_err(|e| match e {
                filing::Error::NoSlices => {
                    Error::Missing(self.run.layout.run(self.run.slug).path(Artifact::Slices))
                }
                other => other.into(),
            })?;
            return Ok((n.clone(), Action::Recorded));
        }
        let text = self.body(Some(slice), &*filing)?;
        let this = self.slice(slice).map_err(Error::Missing)?;
        let areas: Vec<String> = this
            .get("Areas")
            .split(',')
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned)
            .collect();
        let labels = self.draft_labels(Some(&areas));
        let (n, action) = filing.file(&Draft {
            text: &text,
            labels: &labels,
            purpose: Purpose::Slice {
                slice: Some(&this),
                filed: &slots,
                epic: epic.as_ref(),
            },
        })?;
        if slots.len() <= at {
            slots.resize(at + 1, None);
        }
        slots[at] = Some(n.clone());
        self.run.set("slices", &remote::slot_list(&slots))?;
        let draft = Draft {
            text: &text,
            labels: &labels,
            purpose: Purpose::Slice {
                slice: Some(&this),
                filed: &slots,
                epic: epic.as_ref(),
            },
        };
        filing.link(&draft, &n, self.run.now)?;
        Ok((n, action))
    }

    /// split-issue.md, filed once per text: a `posted=split issue=<n> sum=<hash>`
    /// names the issue the text became.
    fn file_split(&mut self) -> Result<(ItemRef, Action), Error> {
        let hosts = self.hosts;
        let filing = hosts.tracker.filing();
        let issue = self.issue()?;
        let text = self.artifact(Artifact::SplitIssue)?;
        let sum = crate::install::hash(&text);
        let filed = self.posted("split")?.into_iter().find_map(|(n, s, _)| {
            if s.as_deref() == Some(sum.as_str()) {
                n
            } else {
                None
            }
        });
        let epic = self.slice_run_epic()?;
        let labels = self.draft_labels(artifacts::draft(&text).areas.as_deref());
        let draft = Draft {
            text: &text,
            labels: &labels,
            purpose: Purpose::Split {
                of: &issue,
                epic: epic.as_ref(),
            },
        };
        if let Some(n) = filed {
            filing.link(&draft, &n, self.run.now)?;
            return Ok((n, Action::Recorded));
        }
        let (n, action) = filing.file(&draft)?;
        let mut split = remote::refs(self.run.read(|r| r.text("split"))?.as_deref());
        if !split.contains(&n) {
            split.push(n.clone());
            self.run.set("split", &remote::ref_list(&split))?;
        }
        self.run.log(&Entry::Posted {
            what: "split",
            issue: n.clone(),
            sum: Some(sum),
            k: None,
        })?;
        filing.link(&draft, &n, self.run.now)?;
        Ok((n, action))
    }
}

/// Follow-up draft `k` filed as `issue`.
fn filed_follow_up(issue: &ItemRef, k: u32) -> Entry {
    Entry::Posted {
        what: "follow-up",
        issue: issue.clone(),
        sum: None,
        k: Some(k),
    }
}
