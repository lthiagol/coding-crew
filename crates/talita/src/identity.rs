//! Identity resolution (ADR 0015): actor, role, session, model and harness,
//! each from its flag or else its env variable. Flags beat env; nothing
//! defaults.

use coding_crew_core::{Actor, Role};
use serde::Serialize;

use crate::error::{Code, Failure};

pub const ENV_PROJECT: &str = "TALITA_PROJECT";
pub const ENV_ACTOR: &str = "TALITA_ACTOR";
pub const ENV_ROLE: &str = "TALITA_ROLE";
pub const ENV_SESSION: &str = "TALITA_SESSION";
pub const ENV_MODEL: &str = "TALITA_MODEL";
pub const ENV_HARNESS: &str = "TALITA_HARNESS";
pub const ENV_NATIVE_SESSION: &str = "TALITA_NATIVE_SESSION";

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Flag,
    Env,
}

/// One resolved part and its source.
#[derive(Debug, Clone, Serialize)]
pub struct Part {
    pub value: String,
    pub source: Source,
}

/// A flag value, else the env variable. An empty value counts as unset.
pub fn resolve(flag: Option<&str>, env: &str) -> Option<Part> {
    if let Some(value) = flag.filter(|v| !v.is_empty()) {
        return Some(Part {
            value: value.to_string(),
            source: Source::Flag,
        });
    }
    std::env::var(env)
        .ok()
        .filter(|v| !v.is_empty())
        .map(|value| Part {
            value,
            source: Source::Env,
        })
}

/// What `--role` names: an agent role, or `human` (a kind, not a role).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleWord {
    Agent(Role),
    Human,
}

impl RoleWord {
    /// `builder` is read as `runner` (ADR 0012).
    pub fn parse(word: &str) -> Result<Self, Failure> {
        Ok(match word {
            "creator" => Self::Agent(Role::Creator),
            "runner" | "builder" => Self::Agent(Role::Runner),
            "reviewer" => Self::Agent(Role::Reviewer),
            "orchestrator" => Self::Agent(Role::Orchestrator),
            "human" => Self::Human,
            other => {
                return Err(Failure::new(
                    Code::InputInvalid,
                    format!(
                        "role `{other}` is not one of creator, runner, builder, reviewer, orchestrator, human"
                    ),
                ));
            }
        })
    }

    /// The task files' word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent(role) => role.as_str(),
            Self::Human => "human",
        }
    }
}

/// The identity flags as given on the command line.
#[derive(Debug, Clone, Default)]
pub struct Flags {
    pub actor: Option<String>,
    pub role: Option<String>,
    pub session: Option<String>,
    pub model: Option<String>,
    pub harness: Option<String>,
    pub native_session: Option<String>,
}

/// What a call resolves to, part by part. Any part may be missing.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub actor: Option<Part>,
    pub role: Option<(Part, RoleWord)>,
    pub session: Option<Part>,
    pub model: Option<Part>,
    pub harness: Option<Part>,
    pub native: Option<Part>,
}

impl Resolved {
    pub fn from_flags(flags: &Flags) -> Result<Self, Failure> {
        let role = resolve(flags.role.as_deref(), ENV_ROLE)
            .map(|part| RoleWord::parse(&part.value).map(|word| (part, word)))
            .transpose()?;
        Ok(Self {
            actor: resolve(flags.actor.as_deref(), ENV_ACTOR),
            role,
            session: resolve(flags.session.as_deref(), ENV_SESSION),
            model: resolve(flags.model.as_deref(), ENV_MODEL),
            harness: resolve(flags.harness.as_deref(), ENV_HARNESS),
            native: resolve(flags.native_session.as_deref(), ENV_NATIVE_SESSION),
        })
    }

    /// The actor of a write. Refuses `identity.missing` for a missing actor
    /// or role, and for an agent without a session. A human's session is not
    /// recorded. `project init` is the one write that needs no identity: it
    /// writes no task and no journal.
    pub fn writer(&self) -> Result<Actor, Failure> {
        let mut missing = Vec::new();
        if self.actor.is_none() {
            missing.push("actor (--as or TALITA_ACTOR)");
        }
        if self.role.is_none() {
            missing.push("role (--role or TALITA_ROLE)");
        }
        let agent = !matches!(self.role, Some((_, RoleWord::Human)));
        if agent && self.session.is_none() {
            missing.push("session (--session or TALITA_SESSION)");
        }
        if !missing.is_empty() {
            return Err(Failure::new(
                Code::IdentityMissing,
                format!("a write needs its {}", missing.join(", ")),
            )
            .remedy("talita session new --as <actor> --role <role>"));
        }
        // A human has no harness session: their events carry neither a
        // session nor a native id (ADR 0021).
        if self.native.is_some() && !agent {
            return Err(Failure::new(
                Code::IdentityMissing,
                "a human's write carries no native session id",
            )
            .remedy("drop --native-session, or write as the agent role that ran"));
        }
        // A native id is resumable only through its harness: without one the
        // entry could not be opened again (ADR 0021).
        if self.native.is_some() && self.harness.is_none() {
            return Err(Failure::new(
                Code::IdentityMissing,
                "a native session id needs its harness (--harness or TALITA_HARNESS)",
            )
            .remedy("pass --harness <harness> with --native-session"));
        }
        let (Some(actor), Some((_, word))) = (&self.actor, &self.role) else {
            unreachable!("checked above");
        };
        Ok(match (word, &self.session) {
            (RoleWord::Agent(role), Some(session)) => {
                if !is_minted(&session.value, role.as_str(), &actor.value) {
                    return Err(Failure::new(
                        Code::IdentityInvalid,
                        format!(
                            "session `{}` is not one talita mints for actor `{}` in role `{}`",
                            session.value,
                            actor.value,
                            role.as_str()
                        ),
                    )
                    .remedy("talita session new --as <actor> --role <role>"));
                }
                Actor::agent(&actor.value, *role).in_session(&session.value)
            }
            _ => Actor::human(&actor.value),
        })
    }
}

/// Whether `session` has the shape `talita session new` mints for this actor
/// and role: `ses-<role>-<actor>-<12 lowercase base32>` (ADR 0015). The actor
/// may hold hyphens, so the prefix is fixed by the call and the tail by length.
/// Format only: nothing checks that talita minted the id.
fn is_minted(session: &str, role: &str, actor: &str) -> bool {
    let prefix = format!("ses-{role}-{actor}-");
    let Some(tail) = session.strip_prefix(prefix.as_str()) else {
        return false;
    };
    tail.len() == 12
        && tail
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::is_minted;

    #[test]
    fn identity_accepts_a_minted_shape() {
        assert!(is_minted(
            "ses-creator-creator-5zxmybsvzgaf",
            "creator",
            "creator"
        ));
        assert!(is_minted(
            "ses-runner-crew-b-tsk52-0-7vqtn2rvkxsv",
            "runner",
            "crew-b-tsk52-0"
        ));
    }

    #[test]
    fn identity_refuses_a_placeholder_or_a_foreign_session() {
        // The literal `null` a failed capture yields, a `-REPLACE` stub, and
        // a session that belongs to another actor or role.
        assert!(!is_minted("null", "runner", "crew-b-tsk20-0"));
        assert!(!is_minted(
            "ses-runner-crew-b-tsk20-0-REPLACE",
            "runner",
            "crew-b-tsk20-0"
        ));
        assert!(!is_minted(
            "ses-creator-creator-5zxmybsvzgaf",
            "runner",
            "creator"
        ));
        assert!(!is_minted(
            "ses-runner-crew-b-tsk52-1-7vqtn2rvkxsv",
            "runner",
            "crew-b-tsk52-0"
        ));
    }

    #[test]
    fn identity_refuses_a_tail_of_the_wrong_length_or_alphabet() {
        assert!(!is_minted("ses-runner-r-7vqtn2rvkxs", "runner", "r"));
        assert!(!is_minted("ses-runner-r-7vqtn2rvkxsvq", "runner", "r"));
        assert!(!is_minted("ses-runner-r-7VQTN2RVKXSV", "runner", "r"));
        assert!(!is_minted("ses-runner-r-7vqtn2rvkxs1", "runner", "r"));
        assert!(!is_minted("ses-runner-r-", "runner", "r"));
    }
}
