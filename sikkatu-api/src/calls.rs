// SPDX-License-Identifier: AGPL-3.0-or-later
//! What every server here has in common, whichever way its clients come: the directory of
//! projects, the limits, and the calls it makes for them ([`crate::jobs`]). Parted from the
//! HTTP server when MCP came next to it (PR 6.8).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sikkatu_ops::packs::Leaves;
use sikkatu_ops::solid::Solids;
use sikkatu_ops::{
    dispatch_with, lock, project_dir, second, staging, trace, Actor, Call, CallCode, CallError,
    Channel, Effect, Env, LlmMode, LlmUse, Registry, Sha256Hex,
};

use crate::cad::Looked;
use crate::jobs::{Asked, Jobs, Keep, Refused};
use crate::lent::{Desk, Late, Lends, Way};
use crate::shelf;
use crate::view::Chosen;

/// The limits of a server; the tests make them smaller.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Connections at a time.
    pub connections: usize,
    /// How long a request may take to come, and an answer to go; a second more for every MiB
    /// of a body.
    pub request: Duration,
    /// How long a client of MCP waits for the reply of a tool. Then it is given the name of a
    /// job: many clients give a tool up after a minute, whatever it was doing.
    pub tool: Duration,
    /// How often such a client is told that its tool is at work, when it asks for that.
    pub notice: Duration,
    /// How long a client that lends its model for a call may keep silent (PR 6.9).
    pub lender: Duration,
    /// Calls at work at a time, those that wait for their turn among them.
    pub calls: usize,
    /// How long a reply is kept for a client that comes back for it.
    pub kept_for: Duration,
    /// How much of them is kept, bytes.
    pub kept_bytes: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            connections: 8,
            request: Duration::from_secs(10),
            tool: Duration::from_secs(45),
            notice: Duration::from_secs(5),
            // A model that waits for a tool may first have something to say to its user.
            lender: Duration::from_secs(180),
            calls: 16,
            kept_for: Duration::from_secs(60 * 60),
            kept_bytes: 64 * 1024 * 1024,
        }
    }
}

/// What a server is started with.
pub struct Settings {
    /// The directory of projects: a call names a project by its directory there.
    pub projects: PathBuf,
    /// The model of every call; else the settings of the project choose it.
    pub llm: Option<LlmMode>,
    pub limits: Limits,
    pub registry: &'static Registry,
    /// Takes a line about every request, but for those of the page that shows a house
    /// ([`crate::http`], `/view`) that went well.
    pub log: Box<dyn Fn(&str) + Send + Sync>,
    /// Ends the program, when a client of the HTTP server asks for that (`POST /stop`).
    pub leave: Box<dyn Fn() + Send + Sync>,
    /// The mark of the package that started the server, which `GET /health` tells: a newer one
    /// knows by it that this program is not the one it has.
    pub package: Option<String>,
    /// The file with the link of this machine to SikkatuCAD, whether it is there or not
    /// ([`sikkatu_ops::exchange::home_link`]).
    pub cad: Option<PathBuf>,
}

impl Settings {
    /// The settings with everything else as usual, no log, no SikkatuCAD, and a server nobody
    /// can end.
    pub fn new(projects: impl Into<PathBuf>) -> Settings {
        Settings {
            projects: projects.into(),
            llm: None,
            limits: Limits::default(),
            registry: Registry::standard(),
            log: Box::new(|_| {}),
            leave: Box::new(|| {}),
            package: None,
            cad: None,
        }
    }
}

/// A call that was begun.
pub(crate) struct Begun {
    /// Its number among the jobs.
    pub n: u64,
    /// Whether it began now; else it is the one that came with the same key before.
    pub now: bool,
    /// Whether it may change a project.
    pub changes: bool,
}

/// What is said of a call before it is made.
#[derive(Default)]
pub(crate) struct About {
    pub op: String,
    pub project: String,
}

/// The calls of the clients of one server.
pub(crate) struct Calls {
    pub settings: Settings,
    pub jobs: Arc<Jobs>,
    /// What a lent model has said too late.
    pub late: Arc<Late>,
    /// The project a page looks at.
    pub looked: Looked,
    /// The one the user has chosen there.
    pub chosen: Chosen,
    /// The houses that are looked at in three dimensions.
    pub solids: Solids,
    /// The document of a maker that is looked at.
    pub leaves: Leaves,
}

impl Calls {
    /// The directory of projects must be there and let files be locked; what the servers
    /// before this one kept there too long goes.
    pub fn open(settings: Settings) -> Result<Calls, CallError> {
        let projects = &settings.projects;
        if !projects.is_dir() {
            let dir = [("dir", projects.display().to_string())];
            let no = CallCode::BadRequest;
            return Err(CallError::with_reason(no, "serve-projects-dir", &dir));
        }
        lock::locks_work(projects)?;
        let now = SystemTime::now();
        staging::sweep(projects, now);
        shelf::sweep(projects, now);
        let jobs = Jobs::new(Keep {
            at_work: settings.limits.calls,
            time: settings.limits.kept_for,
            bytes: settings.limits.kept_bytes,
        });
        Ok(Calls {
            settings,
            jobs: Arc::new(jobs),
            late: Arc::default(),
            looked: Looked::default(),
            chosen: Chosen::default(),
            solids: Solids::default(),
            leaves: Leaves::default(),
        })
    }

    /// The environment of every call that came by `channel`: the agent, whatever the request
    /// says.
    pub fn env(&self, channel: Channel) -> Env<'static> {
        let mut env = Env::new(Actor::Agent, channel);
        env.projects_dir = Some(self.settings.projects.clone());
        env.llm.clone_from(&self.settings.llm);
        let session = match channel {
            Channel::Mcp => trace::MCP_SESSION,
            _ => trace::HTTP_SESSION,
        };
        env.trace = Some(session.to_string());
        env.suanpan = second::installed();
        env.cad.clone_from(&self.settings.cad);
        env
    }

    /// Whose call `call` is, for the log and for the table of jobs: only names that are ones.
    pub fn about(&self, call: &Call) -> About {
        let known = self.settings.registry.get(&call.op);
        let named = call.project.clone().unwrap_or_default();
        let is_one = project_dir(&self.settings.projects, &named).is_ok();
        About {
            op: known.map_or("?", |o| o.name).to_string(),
            project: if is_one { named } else { String::new() },
        }
    }

    /// Begins `call`, which came by `channel`, or finds the one that came with the same key
    /// before. Its client may have a model that it `lends` for the call.
    pub fn begin(
        self: &Arc<Self>,
        call: Call,
        channel: Channel,
        key: Option<(String, Sha256Hex)>,
        lends: Option<Lends>,
    ) -> Result<Begun, Refused> {
        let known = self.settings.registry.get(&call.op);
        // What only reads can simply be asked again, unless the client means to come back.
        let changes = known.is_some_and(|o| o.effect.possible() != [Effect::Read]);
        let asked = Asked {
            op: known.map_or("?", |o| o.name),
            project: Some(self.about(&call).project).filter(|p| !p.is_empty()),
            again: changes || key.is_some(),
            in_turn: changes && known.is_some_and(|o| o.llm == LlmUse::None),
            key,
            progress: Arc::default(),
            desk: lends
                .as_ref()
                .map(|_| Arc::new(Desk::new(Arc::clone(&self.late)))),
        };
        let here = Arc::clone(self);
        let (progress, desk) = (Arc::clone(&asked.progress), asked.desk.clone());
        let (n, now) = self.jobs.start(asked, move |stop| {
            let mut env = here.env(channel);
            env.lent = lends.zip(desk).map(|(lends, desk)| {
                let way = Way {
                    desk,
                    jobs: Arc::clone(&here.jobs),
                    stop: Arc::clone(&stop),
                    patience: here.settings.limits.lender,
                    limited: lends.tokens.is_some(),
                };
                way.lent(&lends)
            });
            env.progress = Some(progress);
            env.stop = Some(stop);
            dispatch_with(here.settings.registry, &call, &env)
        })?;
        Ok(Begun { n, now, changes })
    }
}
