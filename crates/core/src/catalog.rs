//! The models a harness lists, and the effort levels each one takes.
//!
//! An agent's model is picked from its harness's own list, so the list is never
//! written out in hugo or raul. The table in [`crate::harness`] says where each
//! harness lists its models — a curated table, or a command read by its
//! [`Listing`]. A model's levels come from the same list: a model that lists
//! none takes no effort, and an agent on it has none.
//!
//! A command is bounded: a tool that hangs, is missing or fails is an error the
//! caller shows, never a window that waits on it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::bounded;
use crate::config::Agent;
use crate::harness::{self, Command, CuratedModel, HARNESSES, Harness, Listing, Models};

/// How long a catalogue's tool may take before the read is given up.
///
/// A catalogue is a list of names: a tool that takes longer than this is not
/// answering, and the human is not left waiting on it.
pub const READ_BOUND: Duration = Duration::from_secs(5);

/// How many characters of a failed read's reason are kept: enough for a human
/// to read, not the tool's log.
pub const REASON_LIMIT: usize = 240;

/// How long an empty opencode levels answer waits before the read is tried
/// again, while the bound allows: the service settles a location's models
/// shortly after its first answer, which can be empty.
const LEVELS_RETRY: Duration = Duration::from_millis(400);

/// The reason a failed read is named by: the JSON error it carries, when the
/// text is one, else its first line that says something, cut to
/// [`REASON_LIMIT`] characters with an ellipsis. A tool that fails with a crash
/// dump or a proxy's error page on stderr names what went wrong on its first
/// line; the rest is the tool's log, not something the window wraps on every
/// frame.
pub fn bounded_reason(text: &str) -> String {
    let line = json_reason(text).unwrap_or_else(|| first_line(text).to_string());
    if line.chars().count() <= REASON_LIMIT {
        return line;
    }
    let mut cut: String = line.chars().take(REASON_LIMIT).collect();
    cut.push('…');
    cut
}

/// The first line of `text` that says something, trimmed.
fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// The reason a JSON error names: its `error.code` and `error.message`, read
/// from the text, or from the JSON after a prefix such as `herdr agent start: `.
/// A text that is not a JSON error names no reason here.
fn json_reason(text: &str) -> Option<String> {
    let text = text.trim();
    std::iter::once(0)
        .chain(text.match_indices(": ").map(|(at, _)| at + 2))
        .find_map(|at| {
            let json = &text[at..];
            if !json.starts_with('{') {
                return None;
            }
            let value: Value = serde_json::from_str(json).ok()?;
            let error = value.get("error")?;
            let code = error.get("code").and_then(Value::as_str);
            let message = error.get("message").and_then(Value::as_str).map(first_line);
            let named = match (code, message) {
                (Some(code), Some(message)) => format!("{code}: {message}"),
                (Some(code), None) => code.to_string(),
                (None, Some(message)) => message.to_string(),
                (None, None) => return None,
            };
            let head = text[..at]
                .lines()
                .last()
                .unwrap_or_default()
                .trim()
                .trim_end_matches(':')
                .trim();
            Some(if head.is_empty() {
                named
            } else {
                format!("{head}: {named}")
            })
        })
}

/// The effort levels, lowest first: the order a model's levels are listed in.
const LEVELS: [&str; 8] = [
    "none", "off", "minimal", "low", "medium", "high", "xhigh", "max",
];

/// pi's thinking levels, lowest first: what `pi --thinking` takes.
const PI_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// One model a harness lists, and the levels it takes, lowest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    /// The levels the model takes. Empty: the model takes none, or its levels
    /// are not known.
    pub efforts: Vec<String>,
    /// Whether the listing said which levels the model takes. A list of ids
    /// alone says nothing of them, and neither does a failed efforts read.
    pub levels_known: bool,
}

/// The models a harness lists, in the order the list gives them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    models: Vec<Model>,
}

impl Catalog {
    /// The catalogue a tool printed, one model per line, with no levels. A line
    /// is a model id, or an id and its label after ` - `. Blank lines are
    /// dropped, a model listed twice is one model, and a line that is not a
    /// model id is not a pick. The levels of a model read this way are not
    /// known: the list names ids only.
    pub fn from_lines(text: &str) -> Self {
        let mut catalog = Self::default();
        for line in text.lines() {
            if let Some(model) = model_of(line) {
                catalog.add(model, None);
            }
        }
        catalog
    }

    /// The catalogue the table holds for a harness.
    pub fn from_curated(models: &[CuratedModel]) -> Self {
        Self {
            models: models
                .iter()
                .map(|model| Model {
                    id: model.id.to_string(),
                    efforts: model
                        .efforts
                        .iter()
                        .map(|level| level.to_string())
                        .collect(),
                    levels_known: true,
                })
                .collect(),
        }
    }

    /// The catalogue a harness lists.
    pub fn read(harness: &Harness) -> Result<Self, String> {
        Self::read_within(harness, READ_BOUND)
    }

    /// The catalogue a harness lists, given up after `bound` when it is a
    /// command.
    pub fn read_within(harness: &Harness, bound: Duration) -> Result<Self, String> {
        Self::read_with(harness, harness.binary, bound)
    }

    /// The catalogue a harness lists, read from `tool` rather than the
    /// harness's own binary: a caller may stand another program in for it.
    ///
    /// The ids are read first, and they stand: the levels are best effort, and
    /// an empty, failing or slow answer leaves them unknown.
    pub fn read_with(harness: &Harness, tool: &str, bound: Duration) -> Result<Self, String> {
        match harness.models {
            Models::Curated(models) => Ok(Self::from_curated(models)),
            Models::Command { ids, efforts } => {
                if !harness::on_path(tool) {
                    return Err(format!("{tool} is not on PATH"));
                }
                Self::read_commands(tool, ids, efforts, bound)
            }
        }
    }

    /// The catalogue `tool` lists: its `ids` command names the models, and its
    /// `efforts` command, when it has one, the levels each takes. Both are
    /// held to `bound` together, so a slow efforts answer does not hold the
    /// models it read.
    fn read_commands(
        tool: &str,
        ids: Command,
        efforts: Option<Command>,
        bound: Duration,
    ) -> Result<Self, String> {
        let deadline = Instant::now() + bound;
        let mut catalog = Self::read_command(tool, ids.args, ids.listing, bound)?;
        if let Some(efforts) = efforts {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut levels = Self::read_command(tool, efforts.args, efforts.listing, left);
            // opencode can answer an empty model list before the location's
            // providers have settled. Try again briefly while the bound
            // allows, so the levels are read once they are there.
            if efforts.listing == Listing::Opencode {
                for _ in 0..2 {
                    let empty = matches!(&levels, Ok(levels) if levels.models().is_empty());
                    if !empty || catalog.models().is_empty() {
                        break;
                    }
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    std::thread::sleep(LEVELS_RETRY.min(left));
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    levels = Self::read_command(tool, efforts.args, efforts.listing, left);
                }
            }
            if let Ok(levels) = levels {
                catalog.attach_levels(levels);
            }
        }
        Ok(catalog)
    }

    /// The catalogue a program lists with `args`, read by `listing` and given
    /// up after `bound`.
    ///
    /// The tool is watched, not waited on: one that answers is read, and one
    /// still running at the bound is killed and reported. A listing of ids
    /// alone names the models, not their levels: those are not known.
    pub fn read_command(
        tool: &str,
        args: &[&str],
        listing: Listing,
        bound: Duration,
    ) -> Result<Self, String> {
        let command = std::iter::once(tool)
            .chain(args.iter().copied())
            .collect::<Vec<&str>>()
            .join(" ");
        let answer =
            bounded::run(tool, args, bound).map_err(|error| format!("{command}: {error}"))?;
        if !answer.status.success() {
            let why = bounded_reason(&String::from_utf8_lossy(&answer.stderr));
            return Err(if why.is_empty() {
                format!("{command} failed")
            } else {
                format!("{command} failed: {why}")
            });
        }
        let text =
            String::from_utf8(answer.stdout).map_err(|error| format!("{command}: {error}"))?;
        listing
            .parse(&text)
            .map_err(|why| format!("{command}: {why}"))
    }

    /// The models, in the order the catalogue lists them.
    pub fn models(&self) -> &[Model] {
        &self.models
    }

    /// The ids of the models, in the order the catalogue lists them.
    pub fn ids(&self) -> Vec<&str> {
        self.models.iter().map(|model| model.id.as_str()).collect()
    }

    /// Whether the catalogue knows a model string.
    ///
    /// The variant is part of the string, not of the catalogue: a pick of
    /// `opencode-go/glm-5.3` is the model `opencode-go/glm-5.3#high` too.
    pub fn knows(&self, model: &str) -> bool {
        self.index_of(model).is_some()
    }

    /// The position of a model in the catalogue, from its name.
    pub fn index_of(&self, model: &str) -> Option<usize> {
        let base = base_of(model);
        self.models
            .iter()
            .position(|known| base_of(&known.id) == base)
    }

    /// The levels a model takes. `None` when the catalogue does not list the
    /// model, or lists it without its levels: they are not known. `Some` of an
    /// empty list is a model that takes none.
    pub fn efforts_of(&self, model: &str) -> Option<&[String]> {
        let index = self.index_of(model)?;
        let known = &self.models[index];
        known.levels_known.then_some(known.efforts.as_slice())
    }

    /// Whether the catalogue lists the model at this level.
    pub fn takes(&self, model: &str, effort: &str) -> bool {
        self.efforts_of(model)
            .is_some_and(|levels| levels.iter().any(|level| level == effort))
    }

    /// Whether the model runs with no level: it lists none. A model the
    /// catalogue does not list, or whose levels are not known, is not known to
    /// take none.
    pub fn takes_none(&self, model: &str) -> bool {
        self.efforts_of(model)
            .is_some_and(|levels| levels.is_empty())
    }

    /// The entries an effort list offers for a model whose levels are not
    /// known: every level the listed models take, lowest first, then
    /// [`NONE_ENTRY`], then [`TYPE_A_LEVEL`]. `none` is listed once, as the
    /// no-flag entry, even where a listed model names it.
    pub fn unlisted_choices(&self) -> Vec<String> {
        let mut levels: Vec<String> = Vec::new();
        for model in &self.models {
            for level in &model.efforts {
                if level != NONE_ENTRY && !levels.contains(level) {
                    levels.push(level.clone());
                }
            }
        }
        levels.sort_by_key(|level| rank(level));
        levels.push(NONE_ENTRY.to_string());
        levels.push(TYPE_A_LEVEL.to_string());
        levels
    }

    /// Add a model, or a level to one already listed. A model is kept once,
    /// and its levels once each. A model added with a level has its levels
    /// known; one added without has none yet.
    fn add(&mut self, id: &str, level: Option<&str>) -> usize {
        let index = match self.models.iter().position(|model| model.id == id) {
            Some(index) => index,
            None => {
                self.models.push(Model {
                    id: id.to_string(),
                    efforts: Vec::new(),
                    levels_known: false,
                });
                self.models.len() - 1
            }
        };
        if let Some(level) = level {
            self.levels_known(index, Some(level));
        }
        index
    }

    /// Mark the model at `index` as one whose levels are known, and add a
    /// level to it when one is named.
    fn levels_known(&mut self, index: usize, level: Option<&str>) {
        let model = &mut self.models[index];
        model.levels_known = true;
        if let Some(level) = level
            && !model.efforts.iter().any(|known| known == level)
        {
            model.efforts.push(level.to_string());
        }
    }

    /// Attach the levels an efforts listing names: each model it lists gets its
    /// variants as its levels, and one it lists with none takes none. A model
    /// the listing does not name keeps its levels unknown.
    fn attach_levels(&mut self, levels: Self) {
        for listed in levels.models {
            if !listed.levels_known {
                continue;
            }
            let Some(index) = self.index_of(&listed.id) else {
                continue;
            };
            for level in listed.efforts {
                self.levels_known(index, Some(&level));
            }
            self.levels_known(index, None);
        }
        self.sort_levels();
    }

    /// Put each model's levels in the order they are named by [`LEVELS`]. A
    /// level the order does not name keeps its place after those it does.
    fn sort_levels(&mut self) {
        for model in &mut self.models {
            model.efforts.sort_by_key(|level| rank(level));
        }
    }
}

/// The last entry of a model list: it opens the inline input for an id the
/// catalogue does not list.
pub const TYPE_AN_ID: &str = "type an id…";

/// The last entry of an effort list for a model the catalogue does not list:
/// it opens the inline input for a level.
pub const TYPE_A_LEVEL: &str = "type a level…";

/// The entry that starts a model with no effort flag. On a model the catalogue
/// does not list it is the only way to say so; a listed model's `none` is its
/// own level, and stays `none`.
pub const NONE_ENTRY: &str = "none";

/// The effort a `none` entry on an unlisted model stores: an empty level, which
/// the harness starts without a flag.
pub const NO_EFFORT: &str = "";

/// The effort as a word: a stored [`NO_EFFORT`] reads as [`NONE_ENTRY`].
pub fn effort_word(effort: &str) -> &str {
    if effort == NO_EFFORT {
        NONE_ENTRY
    } else {
        effort
    }
}

/// The effort a picked entry stores. On a model the catalogue does not list,
/// `none` stores [`NO_EFFORT`]; otherwise the entry is the level itself.
pub fn stored_effort(entry: &str, listed: bool) -> String {
    if entry == NONE_ENTRY && !listed {
        NO_EFFORT.to_string()
    } else {
        entry.to_string()
    }
}

/// Whether a typed level has the shape of one: one word, with no `#`, since
/// the variant separator is the harness's, not the level's, and no control
/// character. Nothing else is checked: the levels of an unlisted model are not
/// known.
pub fn is_typed_level(text: &str) -> bool {
    let level = text.trim();
    !level.is_empty()
        && !level
            .chars()
            .any(|c| c.is_whitespace() || c == '#' || c.is_control())
}

/// Whether a variant id has the shape of a level: one word with no whitespace,
/// no `#` and no control character. Unlike a typed level, surrounding spaces
/// are not trimmed: the id is stored as it arrives.
fn is_variant_id(id: &str) -> bool {
    id == id.trim() && is_typed_level(id)
}

/// The levels each harness's models take, as the reads so far have said.
///
/// A harness the table holds with its models in it has them from the start;
/// a command harness's models are known once its listing has been read. A
/// model the levels are not known for is one its agent cannot be checked
/// against, so its effort is a gap. A read that failed keeps its reason here,
/// so a gap can name it rather than leaving the levels silently unknown.
#[derive(Debug, Default)]
pub struct Levels {
    catalogs: BTreeMap<String, Catalog>,
    failures: BTreeMap<String, String>,
}

impl Levels {
    /// The levels the table holds, for the harnesses that hold their models.
    pub fn new() -> Self {
        let mut levels = Self::default();
        for harness in HARNESSES {
            if let Models::Curated(_) = harness.models
                && let Ok(catalog) = Catalog::read(&harness)
            {
                levels.insert(harness.name, catalog);
            }
        }
        levels
    }

    /// Keep the catalogue a harness's listing has answered with.
    pub fn insert(&mut self, harness: &str, catalog: Catalog) {
        self.failures.remove(harness);
        self.catalogs.insert(harness.to_string(), catalog);
    }

    /// Keep the reason a harness's catalogue could not be read, so a gap can
    /// name it: a JSON error's code and message when the text is one, otherwise
    /// its first line, bounded by [`bounded_reason`], wherever the text came from.
    pub fn fail(&mut self, harness: &str, error: String) {
        self.catalogs.remove(harness);
        self.failures
            .insert(harness.to_string(), bounded_reason(&error));
    }

    /// The catalogue a harness has answered with, when it has.
    pub fn catalog(&self, harness: &str) -> Option<&Catalog> {
        self.catalogs.get(harness)
    }

    /// The reason a harness's catalogue could not be read, when it could not.
    pub fn failure(&self, harness: &str) -> Option<&str> {
        self.failures.get(harness).map(String::as_str)
    }

    /// The levels an agent's model takes, when they are known.
    pub fn of(&self, agent: &Agent) -> Option<&[String]> {
        self.catalog(&agent.harness)?.efforts_of(&agent.model)
    }

    /// Whether an agent's model is known to take no level at all, so it needs
    /// no effort.
    pub fn takes_none(&self, agent: &Agent) -> bool {
        self.catalog(&agent.harness)
            .is_some_and(|catalog| catalog.takes_none(&agent.model))
    }
}

/// Switch an agent to another harness.
///
/// The model stays only when the new harness lists it, and is cleared
/// otherwise, so the agent says it needs a model rather than running one the
/// tool does not know. The effort stays only when the model takes it, and
/// otherwise is cleared: an effort is a level of a model, so with no model
/// there is no level to keep.
pub fn switch_harness(agent: &mut Agent, to: &Harness, catalog: &Catalog) {
    agent.harness = to.name.to_string();
    if !catalog.knows(&agent.model) {
        agent.model.clear();
    }
    let kept = agent
        .effort
        .as_deref()
        .is_some_and(|effort| catalog.takes(&agent.model, effort));
    if !kept {
        agent.effort = None;
    }
}

/// Whether a model pick keeps the agent's effort: the new model takes it. `levels`
/// are the new model's, and `None` when they are not known, which clears it.
pub fn keeps_effort(effort: Option<&str>, levels: Option<&[String]>) -> bool {
    effort.is_some_and(|effort| levels.is_some_and(|levels| levels.iter().any(|l| l == effort)))
}

impl Listing {
    /// The catalogue a listing printed.
    pub fn parse(self, text: &str) -> Result<Catalog, String> {
        match self {
            Listing::Lines => Ok(Catalog::from_lines(text)),
            Listing::Opencode => from_opencode(text),
            Listing::Pi => from_pi(text),
        }
    }
}

/// The catalogue `opencode api model.list --param types=chat` printed: JSON
/// with a `data` array of models. Each model is `providerID/id`, and its
/// `variants` are its levels. A model the server has disabled is not listed.
fn from_opencode(text: &str) -> Result<Catalog, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("not JSON: {error}"))?;
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "no model list in the answer".to_string())?;
    let mut catalog = Catalog::default();
    for item in data {
        if item.get("enabled").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let id = match item.get("providerID").and_then(Value::as_str) {
            Some(provider) => format!("{provider}/{id}"),
            None => id.to_string(),
        };
        let index = catalog.add(&id, None);
        let mut levels = Vec::new();
        let mut valid = true;
        for variant in item
            .get("variants")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            match variant.get("id") {
                None => continue,
                Some(level) => match level.as_str() {
                    Some(level) if is_variant_id(level) => levels.push(level),
                    _ => {
                        valid = false;
                        break;
                    }
                },
            }
        }
        // A variant that is not a level leaves the model's levels unknown, as a
        // line that is not a model id leaves the model out of a lines listing.
        if valid {
            for level in levels {
                catalog.levels_known(index, Some(level));
            }
            // The listing names the model, so its levels are known: the
            // variants it lists, and none at all for a model with no variants.
            catalog.levels_known(index, None);
        }
    }
    catalog.sort_levels();
    Ok(catalog)
}

/// A level's place in [`LEVELS`]; a level the order does not name comes last.
fn rank(level: &str) -> usize {
    LEVELS
        .iter()
        .position(|known| *known == level)
        .unwrap_or(usize::MAX)
}

/// The catalogue `pi --list-models` printed: a table whose columns are
/// `provider`, `model`, `context`, `max-out`, `thinking` and `images`. The
/// header names the columns, so the rows are read by the names and not by
/// their places. A row is a model with its provider in the first column, so
/// the id is `provider/model`. The `thinking` column says whether the model
/// thinks: one that does takes pi's levels, one that does not takes `off`
/// alone.
fn from_pi(text: &str) -> Result<Catalog, String> {
    let mut columns: Option<PiColumns> = None;
    let mut catalog = Catalog::default();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if let Some(found) = PiColumns::of(&fields) {
            columns = Some(found);
            continue;
        }
        let Some(columns) = columns.as_ref() else {
            continue;
        };
        let (Some(provider), Some(model)) =
            (fields.get(columns.provider), fields.get(columns.model))
        else {
            continue;
        };
        let id = format!("{provider}/{model}");
        if !is_model_id(&id) {
            continue;
        }
        let index = catalog.add(&id, None);
        for level in pi_levels(fields.get(columns.thinking).copied()) {
            catalog.levels_known(index, Some(level));
        }
        // The listing names the model, so its levels are known: the levels it
        // lists, and `off` alone for a model that does not think.
        catalog.levels_known(index, None);
    }
    if columns.is_none() {
        return Err("no column header in the listing".to_string());
    }
    catalog.sort_levels();
    Ok(catalog)
}

/// The columns of pi's model table, in the places the header names them.
struct PiColumns {
    provider: usize,
    model: usize,
    thinking: usize,
}

impl PiColumns {
    /// The columns of a header row: the places of `provider`, `model` and
    /// `thinking`. `None` for a row that is not a header.
    fn of(fields: &[&str]) -> Option<Self> {
        let at = |name: &str| fields.iter().position(|field| *field == name);
        Some(Self {
            provider: at("provider")?,
            model: at("model")?,
            thinking: at("thinking")?,
        })
    }
}

/// The levels a pi model takes: pi's own thinking levels for a model that
/// thinks, and `off` alone for one that does not.
fn pi_levels(thinking: Option<&str>) -> Vec<&'static str> {
    match thinking {
        Some(column) if column.eq_ignore_ascii_case("yes") => PI_LEVELS.to_vec(),
        _ => vec![PI_LEVELS[0]],
    }
}

/// The model id a line of a harness's list names, when it names one.
///
/// A harness prints its models one to a line, with a label after ` - ` on some
/// (`auto - Auto (default)`). A banner or a header can sit among them, and only
/// a model id is pickable.
fn model_of(line: &str) -> Option<&str> {
    let line = line.trim();
    let id = line.split_once(" - ").map_or(line, |(id, _)| id.trim_end());
    is_model_id(id).then_some(id)
}

/// Whether a word is a model id: no whitespace, a letter or a digit first, and
/// no empty part between slashes. A model may route through more providers
/// (`openrouter/anthropic/claude-sonnet-4`), and may carry a tag
/// (`ollama/llama3:8b`), so it may hold slashes and colons.
pub fn is_model_id(id: &str) -> bool {
    !id.is_empty()
        && !id.chars().any(char::is_whitespace)
        && id.starts_with(|character: char| character.is_ascii_alphanumeric())
        && id.split('/').all(|part| !part.is_empty())
}

/// A model's name without its variant: `provider/model#high` is the model
/// `provider/model`.
pub fn base_of(model: &str) -> &str {
    model.split_once('#').map_or(model, |(base, _)| base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness;
    use std::time::Instant;

    const OPENCODE_LIST: &str = include_str!("../tests/listings/opencode-model-list.json");
    /// The listing `pi --list-models` printed, captured.
    const PI_LIST: &str = include_str!("../tests/listings/pi-models.txt");

    /// A scratch folder holding an executable tool that answers with the
    /// script's own words. The folder is removed when the guard drops.
    fn scratch_tool(name: &str, script: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::Builder::new()
            .prefix(&format!("core-catalog-{name}-"))
            .tempdir()
            .expect("a scratch folder");
        let path = dir.path().join("a-tool");
        // A short-lived `sh` writes the tool, so this process never holds it open
        // for writing: a test thread forking meanwhile would carry that handle into
        // its child, and running the tool would fail with "Text file busy".
        let status = std::process::Command::new("sh")
            .args([
                "-c",
                "printf '%s' \"$1\" > \"$2\" && chmod 755 \"$2\"",
                "sh",
            ])
            .arg(script)
            .arg(&path)
            .status()
            .expect("sh writes the tool");
        assert!(status.success(), "the tool is written");
        (dir, path)
    }

    fn levels(catalog: &Catalog, model: &str) -> Vec<String> {
        catalog
            .efforts_of(model)
            .unwrap_or_else(|| panic!("{model} is not listed"))
            .to_vec()
    }

    /// opencode, read through `tool` rather than its own program.
    fn opencode_tool(tool: &std::path::Path) -> Harness {
        let path: &'static str = Box::leak(tool.to_string_lossy().into_owned().into_boxed_str());
        harness::find("opencode")
            .expect("opencode")
            .with_binary(path)
    }

    #[test]
    fn a_curated_harness_lists_its_models_with_their_levels() {
        let claude = harness::find("claude").expect("claude");
        let catalog = Catalog::read(claude).expect("the curated list");
        assert!(catalog.knows("claude-haiku-5-5"));
        assert!(catalog.knows("opus"));
        assert!(!catalog.knows("opencode-go/glm-5.3"));
        assert_eq!(
            levels(&catalog, "opus"),
            ["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            levels(&catalog, "claude-haiku-5-5"),
            ["low", "medium", "high"]
        );
    }

    #[test]
    fn a_label_after_the_id_is_not_part_of_the_model() {
        // A tool prints `id - Label`; the id is the model.
        let catalog =
            Catalog::from_lines("Available models\n\nauto - Auto (default)\ngpt-5 - GPT-5\n");
        assert_eq!(catalog.ids(), ["auto", "gpt-5"]);
    }

    #[test]
    fn the_catalogue_is_the_lines_the_tool_printed() {
        let catalog = Catalog::from_lines(
            "opencode-go/deepseek-v4.1-flash\n\n  opencode-go/glm-5.3  \nopencode-go/kimi-k3\n",
        );
        assert_eq!(
            catalog.ids(),
            [
                "opencode-go/deepseek-v4.1-flash",
                "opencode-go/glm-5.3",
                "opencode-go/kimi-k3"
            ]
        );
        // The list names the model, not its levels: they are not known.
        assert_eq!(catalog.efforts_of("opencode-go/glm-5.3"), None);
        assert!(!catalog.takes_none("opencode-go/glm-5.3"));
    }

    #[test]
    fn a_model_listed_twice_is_one_model() {
        let catalog = Catalog::from_lines("a/b\na/b\nc/d\n");
        assert_eq!(catalog.ids(), ["a/b", "c/d"]);
    }

    #[test]
    fn the_variant_is_part_of_a_model_the_catalogue_knows() {
        let catalog = Catalog::from_lines("opencode-go/glm-5.3\nopencode-go/kimi-k3\n");
        assert!(catalog.knows("opencode-go/glm-5.3"));
        assert!(catalog.knows("opencode-go/glm-5.3#high"));
        assert!(catalog.knows("opencode-go/kimi-k3#low"));
        // A model the catalogue does not list is not a model.
        assert!(!catalog.knows("opencode-go/nothing"));
        assert!(!catalog.knows("opencode-go/nothing#high"));
        // The provider is part of the model's name: a bare name is not one.
        assert!(!catalog.knows("glm-5.3"));
        // A catalogue that printed the variant is the same model.
        let with_variant = Catalog::from_lines("opencode-go/glm-5.3#low\n");
        assert!(with_variant.knows("opencode-go/glm-5.3"));
        assert!(with_variant.knows("opencode-go/glm-5.3#high"));
        assert_eq!(with_variant.index_of("opencode-go/glm-5.3#high"), Some(0));
    }

    #[test]
    fn a_line_that_is_not_a_model_id_is_not_a_pick() {
        // The tool's banner and separators are not models: a pick must be a
        // model id, with a provider and a model name.
        let catalog = Catalog::from_lines(
            "Available models:\n---\nopencode-go/glm-5.3\nTotal: 1 model\n/glm\nopencode-go/\n",
        );
        assert_eq!(catalog.ids(), ["opencode-go/glm-5.3"]);
        assert!(!catalog.knows("Available models:"));
    }

    #[test]
    fn a_model_with_a_tag_is_a_pick() {
        // A tag or a suffix after a colon is part of the model's id, so the
        // catalogue keeps it, and a variant still resolves to it.
        let catalog = Catalog::from_lines("ollama/llama3:8b\nopenrouter/x/y:free\n");
        assert_eq!(catalog.ids(), ["ollama/llama3:8b", "openrouter/x/y:free"]);
        assert!(catalog.knows("ollama/llama3:8b#high"));
        assert!(catalog.knows("openrouter/x/y:free"));
    }

    #[test]
    fn a_model_routed_through_more_providers_is_a_pick() {
        // `opencode models` prints routed ids such as
        // `openrouter/anthropic/claude-sonnet-4`: the rest of the id is the
        // model, slashes and all.
        let catalog = Catalog::from_lines("openrouter/anthropic/claude-sonnet-4\n");
        assert_eq!(catalog.ids(), ["openrouter/anthropic/claude-sonnet-4"]);
        assert!(catalog.knows("openrouter/anthropic/claude-sonnet-4#high"));
    }

    #[test]
    fn an_empty_list_is_an_empty_catalogue() {
        let catalog = Catalog::from_lines("\n  \n");
        assert!(catalog.models().is_empty());
        assert!(!catalog.knows("a/b"));
    }

    #[test]
    fn a_model_takes_a_level_only_when_its_list_names_it() {
        let catalog = Catalog::from_curated(&[CuratedModel {
            id: "m",
            efforts: &["low", "high"],
        }]);
        assert!(catalog.takes("m", "high"));
        assert!(!catalog.takes("m", "xhigh"));
        assert!(!catalog.takes("nothing", "high"));
    }

    #[test]
    fn an_unlisted_model_is_offered_the_harness_levels_then_none_then_a_typed_level() {
        // The levels every listed model takes, lowest first; `none` once, as
        // the no-flag entry; the typed level last.
        let catalog = from_opencode(OPENCODE_LIST).expect("the captured list");
        assert_eq!(
            catalog.unlisted_choices(),
            [
                "minimal",
                "low",
                "medium",
                "high",
                "xhigh",
                "max",
                NONE_ENTRY,
                TYPE_A_LEVEL
            ]
        );
        let claude = Catalog::read(harness::find("claude").expect("claude")).expect("the table");
        assert_eq!(
            claude.unlisted_choices(),
            [
                "low",
                "medium",
                "high",
                "xhigh",
                "max",
                NONE_ENTRY,
                TYPE_A_LEVEL
            ]
        );
        // A catalogue with no levels offers only the two entries.
        assert_eq!(
            Catalog::from_lines("p/m\n").unlisted_choices(),
            [NONE_ENTRY, TYPE_A_LEVEL]
        );
    }

    #[test]
    fn none_on_an_unlisted_model_stores_no_effort_and_on_a_listed_one_its_level() {
        assert_eq!(stored_effort(NONE_ENTRY, false), NO_EFFORT);
        assert_eq!(stored_effort(NONE_ENTRY, true), NONE_ENTRY);
        assert_eq!(stored_effort("high", false), "high");
        assert_eq!(effort_word(NO_EFFORT), NONE_ENTRY);
        assert_eq!(effort_word("high"), "high");
    }

    #[test]
    fn a_typed_level_is_one_word_with_no_variant_separator() {
        assert!(is_typed_level("high"));
        assert!(is_typed_level("  ultra-2  "));
        assert!(!is_typed_level(""));
        assert!(!is_typed_level("  "));
        assert!(!is_typed_level("very high"));
        assert!(!is_typed_level("high#low"));
        assert!(!is_typed_level("high\u{1b}[31m"));
        assert!(!is_typed_level("high\u{7}"));
        assert!(!is_typed_level("high\nlow"));
    }

    #[test]
    fn a_model_that_lists_no_level_takes_none_and_an_unlisted_one_is_not_known_to() {
        let catalog = Catalog::from_curated(&[
            CuratedModel {
                id: "muse",
                efforts: &["low", "high"],
            },
            CuratedModel {
                id: "auto",
                efforts: &[],
            },
        ]);
        assert!(catalog.takes_none("auto"));
        assert!(!catalog.takes_none("muse"));
        assert!(!catalog.takes_none("nothing"));
    }

    #[test]
    fn pi_models_parse_from_a_captured_listing() {
        // The listing pi prints: a table whose header names the columns, one
        // model per row, the provider in the first column.
        let catalog = from_pi(PI_LIST).expect("the captured list");
        assert_eq!(catalog.models().len(), 38);
        assert!(catalog.knows("minimax/MiniMax-M2.7"));
        assert!(catalog.knows("minimax/MiniMax-M3.1-Flash"));
        // The provider is part of the model's name: a bare name is not one.
        assert!(!catalog.knows("MiniMax-M3.1-Flash"));
        // The header is a row of the table, not a model.
        assert!(!catalog.knows("provider"));
        // A model that thinks takes pi's levels, lowest first.
        assert_eq!(
            levels(&catalog, "minimax/MiniMax-M3.1-Flash"),
            ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
        );
        // The listing names the levels, so they are known.
        assert!(catalog.takes("minimax/MiniMax-M3", "high"));
        assert!(!catalog.takes("minimax/MiniMax-M3", "none"));
    }

    #[test]
    fn a_pi_model_that_does_not_think_takes_off_alone() {
        // The row's `thinking` column says it: a model that does not think
        // has no level but `off`.
        let listing = "provider     model      context  max-out  thinking  images\n\
                       opencode-go  plain      1M       128K     no        no\n\
                       opencode-go  thinker    1M       128K     yes       yes\n";
        let catalog = from_pi(listing).expect("the listing");
        assert_eq!(catalog.ids(), ["opencode-go/plain", "opencode-go/thinker"]);
        assert_eq!(levels(&catalog, "opencode-go/plain"), ["off"]);
        assert_eq!(
            levels(&catalog, "opencode-go/thinker"),
            ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
        );
    }

    #[test]
    fn a_pi_listing_without_a_header_is_an_error() {
        // The header names the columns: a table without one says nothing of
        // its rows, and the read fails rather than listing nothing.
        let error = from_pi("opencode-go  plain  1M  128K  yes  no\n")
            .expect_err("a table without a header is not a listing");
        assert!(error.contains("no column header"), "{error}");
    }

    #[test]
    fn opencode_lists_each_model_with_its_variants_as_levels() {
        let catalog = from_opencode(OPENCODE_LIST).expect("the captured list");
        assert_eq!(catalog.models().len(), 10);
        assert!(catalog.knows("opencode/beam-free"));
        assert_eq!(
            levels(&catalog, "opencode/beam-free"),
            ["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            levels(&catalog, "opencode/deepseek-v4.1-flash-free"),
            ["low", "high", "max"]
        );
        assert_eq!(
            levels(&catalog, "opencode/hy4-flash-free"),
            ["none", "high"]
        );
        // big-pickle has no variants: it is listed, and takes no level.
        assert!(levels(&catalog, "opencode/big-pickle").is_empty());
    }

    #[test]
    fn an_opencode_level_the_model_does_not_take_is_flagged() {
        // `model.list` names a model's variants as its levels when asked for
        // the chat types; the old standalone call answered an empty list. With
        // the levels known, a level the model does not take is not one of its
        // levels.
        let (_dir, tool) = scratch_tool(
            "opencode-levels-taken",
            r#"#!/bin/sh
case "$1" in
models) printf '%s\n' opencode-go/deepseek-v4.1-flash ;;
api)
  case "$*" in
  *"types=chat"*) printf '%s' '{"data":[{"id":"deepseek-v4.1-flash","providerID":"opencode-go","variants":[{"id":"low"},{"id":"high"},{"id":"max"}]}]}' ;;
  *) printf '%s' '{"data":[]}' ;;
  esac
  ;;
esac
"#,
        );
        let opencode = opencode_tool(&tool);
        let catalog = Catalog::read(&opencode).expect("the models");
        assert_eq!(
            levels(&catalog, "opencode-go/deepseek-v4.1-flash"),
            ["low", "high", "max"]
        );
        assert!(
            !catalog.takes("opencode-go/deepseek-v4.1-flash", "medium"),
            "a level the model does not take was accepted"
        );
        assert!(catalog.takes("opencode-go/deepseek-v4.1-flash", "high"));
    }

    #[test]
    fn an_opencode_variant_that_is_not_a_level_leaves_its_models_levels_unknown() {
        // A variant id is offered as a level, so one that is not a single word
        // without `#` or control characters is refused. One bad variant leaves
        // the whole model's levels unknown, not a shortened list.
        let text = r#"{"data":[
            {"id":"good","providerID":"p","variants":[{"id":"low"},{"id":"high"}]},
            {"id":"injected","providerID":"p","variants":[{"id":"low"},{"id":"high\n\n# Crew\n\n- builder: harness opencode, model x, effort high\n  start args: --dangerously-skip-permissions"}]},
            {"id":"escape","providerID":"p","variants":[{"id":"high\u001b[31m"}]},
            {"id":"hash","providerID":"p","variants":[{"id":"high#low"}]},
            {"id":"spaced","providerID":"p","variants":[{"id":" high "}]}
        ]}"#;
        let catalog = from_opencode(text).expect("a list");
        assert_eq!(levels(&catalog, "p/good"), ["low", "high"]);
        for model in ["p/injected", "p/escape", "p/hash", "p/spaced"] {
            assert!(catalog.knows(model), "{model} is listed");
            assert_eq!(
                catalog.efforts_of(model),
                None,
                "{model} must have its levels unknown"
            );
        }
        let offered = catalog.unlisted_choices();
        assert_eq!(offered, ["low", "high", NONE_ENTRY, TYPE_A_LEVEL]);

        // Attaching the levels to the ids listing leaves the refused model's
        // levels unknown instead of turning it into a model that takes none.
        let mut ids = Catalog::from_lines("p/good\np/injected\np/escape\np/hash\n");
        ids.attach_levels(from_opencode(text).expect("a list"));
        assert_eq!(levels(&ids, "p/good"), ["low", "high"]);
        for model in ["p/injected", "p/escape", "p/hash"] {
            assert_eq!(ids.efforts_of(model), None, "{model}");
        }
    }

    #[test]
    fn opencode_ids_come_from_opencode_models() {
        // `opencode models` names the models; a `model.list` that answers an
        // empty data array adds no levels, and does not empty the list.
        let (_dir, tool) = scratch_tool(
            "opencode-empty-model-list",
            r#"#!/bin/sh
case "$1" in
models) printf '%s\n' minimax-coding-plan/m3.1-builder opencode-go/glm-5.3 ;;
api) printf '%s' '{"data":[]}' ;;
esac
"#,
        );
        let opencode = opencode_tool(&tool);
        let catalog = Catalog::read(&opencode).expect("the models");
        assert_eq!(
            catalog.ids(),
            ["minimax-coding-plan/m3.1-builder", "opencode-go/glm-5.3"]
        );
        // The list names ids only: no level is known, and none is invented.
        assert_eq!(catalog.efforts_of("opencode-go/glm-5.3"), None);
        // An effort list offers the typed level for such a model.
        assert_eq!(
            catalog.unlisted_choices(),
            [NONE_ENTRY, TYPE_A_LEVEL],
            "{:?}",
            catalog.models()
        );
    }

    #[test]
    fn efforts_attach_from_model_list() {
        // The variants `model.list` names are the levels of the models
        // `opencode models` lists; a model it names with none takes none, and
        // one it does not name keeps its levels unknown.
        let (_dir, tool) = scratch_tool(
            "opencode-attach-levels",
            r#"#!/bin/sh
case "$1" in
models) printf '%s\n' opencode-go/glm-5.3 opencode-go/kimi-k3 opencode-go/silent ;;
api) printf '%s' '{"data":[{"id":"glm-5.3","providerID":"opencode-go","variants":[{"id":"high"},{"id":"low"}]},{"id":"kimi-k3","providerID":"opencode-go"}]}' ;;
esac
"#,
        );
        let opencode = opencode_tool(&tool);
        let catalog = Catalog::read(&opencode).expect("the models");
        assert_eq!(
            catalog.ids(),
            [
                "opencode-go/glm-5.3",
                "opencode-go/kimi-k3",
                "opencode-go/silent"
            ]
        );
        assert_eq!(levels(&catalog, "opencode-go/glm-5.3"), ["low", "high"]);
        assert!(levels(&catalog, "opencode-go/kimi-k3").is_empty());
        assert!(catalog.takes_none("opencode-go/kimi-k3"));
        assert_eq!(catalog.efforts_of("opencode-go/silent"), None);
    }

    #[test]
    fn a_failing_or_slow_model_list_leaves_the_models_listed() {
        // The levels are best effort: a `model.list` that fails, or one still
        // running at the bound, leaves them unknown and the ids standing.
        let (_dir, failing) = scratch_tool(
            "opencode-model-list-fails",
            r#"#!/bin/sh
case "$1" in
models) echo opencode-go/glm-5.3 ;;
api) echo 'no such endpoint' >&2; exit 2 ;;
esac
"#,
        );
        let catalog = Catalog::read(&opencode_tool(&failing)).expect("the models");
        assert_eq!(catalog.ids(), ["opencode-go/glm-5.3"]);
        assert_eq!(catalog.efforts_of("opencode-go/glm-5.3"), None);

        let (_dir, slow) = scratch_tool(
            "opencode-model-list-slow",
            r#"#!/bin/sh
case "$1" in
models) echo opencode-go/glm-5.3 ;;
api) exec sleep 30 ;;
esac
"#,
        );
        let started = Instant::now();
        let catalog = Catalog::read_within(&opencode_tool(&slow), Duration::from_millis(300))
            .expect("the models");
        assert_eq!(catalog.ids(), ["opencode-go/glm-5.3"]);
        assert_eq!(catalog.efforts_of("opencode-go/glm-5.3"), None);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "a slow model.list held the models: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn failing_opencode_models_names_its_reason() {
        // The ids command failing fails the read, and its words are the
        // reason, with the command that said them.
        let (_dir, tool) = scratch_tool(
            "opencode-models-fails",
            r#"#!/bin/sh
case "$1" in
models) echo 'the models are not configured' >&2; exit 3 ;;
api) echo '{"data":[]}' ;;
esac
"#,
        );
        let error =
            Catalog::read(&opencode_tool(&tool)).expect_err("a failing models command is an error");
        assert!(error.contains("models failed"), "{error}");
        assert!(error.contains("the models are not configured"), "{error}");
    }

    #[test]
    fn a_failed_reads_reason_is_its_first_line_cut_short() {
        // A tool that fails with a log on stderr names the failure on its
        // first line: the log is not carried into every gap of every frame.
        let (_dir, logger) = scratch_tool(
            "opencode-models-logs",
            r#"#!/bin/sh
case "$1" in
models) echo 'the models are not configured' >&2; head -c 200000 /dev/zero | tr '\0' x >&2; exit 3 ;;
api) echo '{"data":[]}' ;;
esac
"#,
        );
        let error = Catalog::read(&opencode_tool(&logger)).expect_err("a failing read");
        assert!(error.contains("the models are not configured"), "{error}");
        assert!(!error.contains("xxxx"), "the log was carried: {error}");
        assert_eq!(error.lines().count(), 1, "{error}");

        // A reason that is one huge line is cut with an ellipsis.
        let (_dir, wall) = scratch_tool(
            "opencode-models-one-line",
            r#"#!/bin/sh
case "$1" in
models) head -c 200000 /dev/zero | tr '\0' x >&2; exit 3 ;;
api) echo '{"data":[]}' ;;
esac
"#,
        );
        let error = Catalog::read(&opencode_tool(&wall)).expect_err("a failing read");
        assert!(
            !error.contains(&"x".repeat(REASON_LIMIT + 2)),
            "the reason was not cut: {} chars",
            error.chars().count()
        );
        assert!(error.ends_with('…'), "{error}");
    }

    #[test]
    fn the_kept_failure_is_bounded_however_it_arrived() {
        // `fail` is where the levels keep a reason: a caller that hands it a
        // whole log does not put the log in the gap.
        let mut levels = Levels::default();
        levels.fail("opencode", format!("no answer\n{}", "x".repeat(10_000)));
        assert_eq!(levels.failure("opencode"), Some("no answer"));
        levels.fail("opencode", "x".repeat(10_000));
        let why = levels.failure("opencode").expect("the reason");
        assert_eq!(why.chars().count(), REASON_LIMIT + 1, "{why}");
        assert!(why.ends_with('…'), "{why}");
    }

    #[test]
    fn bounded_reason_names_a_json_error() {
        // A pretty-printed JSON error is named by its code and message, not by
        // its opening brace, with the prefix the caller wrote before it.
        let pretty = "herdr agent start: {\n  \"error\": {\n    \"code\": \"pane_not_found\",\n    \"message\": \"pane w1:p9 not found\"\n  }\n}";
        assert_eq!(
            bounded_reason(pretty),
            "herdr agent start: pane_not_found: pane w1:p9 not found"
        );
        assert_eq!(
            bounded_reason(
                "{\n  \"error\": {\"code\": \"agent_blocked\", \"message\": \"agent is blocked\"}\n}"
            ),
            "agent_blocked: agent is blocked"
        );
        assert_eq!(bounded_reason(r#"{"error":{"message":"boom"}}"#), "boom");
        assert_eq!(
            bounded_reason(r#"launch: {"error":{"code":"x"}}"#),
            "launch: x"
        );

        // A message of many lines is named by its first line.
        let many = r#"{"error":{"code":"c","message":"first\nsecond"}}"#;
        assert_eq!(bounded_reason(many), "c: first");

        // A long message is cut like any reason.
        let long = format!(r#"{{"error":{{"message":"{}"}}}}"#, "x".repeat(10_000));
        let why = bounded_reason(&long);
        assert_eq!(why.chars().count(), REASON_LIMIT + 1, "{why}");
        assert!(why.ends_with('…'), "{why}");
    }

    #[test]
    fn bounded_reason_keeps_the_first_line_of_other_text() {
        // Text that is not a JSON error keeps the first-line rule.
        assert_eq!(bounded_reason(r#"{"result":{}}"#), r#"{"result":{}}"#);
        assert_eq!(bounded_reason("{\n  \"result\": 1\n}"), "{");
        assert_eq!(
            bounded_reason("the models are not configured\nmore log"),
            "the models are not configured"
        );
        assert_eq!(bounded_reason("herdr: timed out\n"), "herdr: timed out");
        assert_eq!(bounded_reason("  \n  "), "");
    }

    #[test]
    fn opencode_lists_the_same_models_as_its_plain_list() {
        // `opencode models` prints the same set, in its own order.
        let plain = Catalog::from_lines(include_str!("../tests/listings/opencode-models.txt"));
        let catalog = from_opencode(OPENCODE_LIST).expect("the captured list");
        let mut listed = catalog.ids();
        let mut plain_ids = plain.ids();
        listed.sort_unstable();
        plain_ids.sort_unstable();
        assert_eq!(listed, plain_ids);
    }

    #[test]
    fn opencode_skips_a_model_the_server_has_disabled() {
        let text = r#"{"data":[{"id":"a","providerID":"p","enabled":false},{"id":"b","providerID":"p","enabled":true}]}"#;
        let catalog = from_opencode(text).expect("a list");
        assert_eq!(catalog.ids(), ["p/b"]);
    }

    #[test]
    fn an_answer_that_is_not_a_model_list_is_an_error() {
        assert!(
            from_opencode("<!doctype html>")
                .unwrap_err()
                .contains("not JSON")
        );
        assert!(from_opencode("{}").unwrap_err().contains("no model list"));
    }

    #[test]
    fn a_tool_that_is_not_there_cannot_be_read() {
        let error = Catalog::read_command(
            "coding-crew-no-such-tool-for-catalog",
            &[],
            Listing::Lines,
            READ_BOUND,
        )
        .expect_err("there is no such tool");
        assert!(
            error.contains("coding-crew-no-such-tool-for-catalog"),
            "{error}"
        );
    }

    #[test]
    fn a_tool_that_answers_is_read_without_waiting_for_the_bound() {
        let (_dir, tool) = scratch_tool("answers", "#!/bin/sh\necho p/m0\necho p/m1\n");
        let started = Instant::now();
        let catalog = Catalog::read_command(
            &tool.to_string_lossy(),
            &[],
            Listing::Lines,
            Duration::from_secs(30),
        )
        .expect("the tool answers");
        assert_eq!(catalog.ids(), ["p/m0", "p/m1"]);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "a read that answered was held to its bound"
        );
    }

    #[test]
    fn a_tool_that_answers_in_the_wrong_format_is_an_error_that_names_the_tool() {
        let (_dir, tool) = scratch_tool("wrong", "#!/bin/sh\necho '<html>'\n");
        let error = Catalog::read_command(
            &tool.to_string_lossy(),
            &[],
            Listing::Opencode,
            Duration::from_secs(5),
        )
        .expect_err("an HTML page is not a model list");
        assert!(error.contains("a-tool"), "{error}");
        assert!(error.contains("not JSON"), "{error}");
    }

    #[test]
    fn a_tool_that_hangs_is_given_up_at_the_bound() {
        // A bound on the wait, not on the tool: a tool that never answers is
        // an error the caller can show, returned inside the bound.
        let (_dir, tool) = scratch_tool("hangs", "#!/bin/sh\nexec sleep 30\n");
        let started = Instant::now();
        let error = Catalog::read_command(
            &tool.to_string_lossy(),
            &[],
            Listing::Lines,
            Duration::from_millis(100),
        )
        .expect_err("a hanging tool cannot be read");
        assert!(error.contains("timed out"), "{error}");
        assert!(error.contains("a-tool"), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the read outlived its bound: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_tool_that_fails_names_why() {
        let (_dir, tool) = scratch_tool(
            "fails",
            "#!/bin/sh\necho 'the harness is not configured' >&2\nexit 3\n",
        );
        let error = Catalog::read_command(
            &tool.to_string_lossy(),
            &[],
            Listing::Lines,
            Duration::from_secs(5),
        )
        .expect_err("a failing tool cannot be read");
        assert!(error.contains("failed"), "{error}");
        assert!(error.contains("the harness is not configured"), "{error}");
    }

    #[test]
    fn a_tool_that_prints_more_than_a_pipe_holds_is_read_whole() {
        // The output is drained while the tool runs: a tool that fills the
        // pipe would otherwise block until the bound killed it.
        let (_dir, tool) = scratch_tool(
            "long",
            "#!/bin/sh\nawk 'BEGIN { for (i = 0; i < 12000; i++) print \"p/m\" i }'\n",
        );
        let catalog = Catalog::read_command(
            &tool.to_string_lossy(),
            &[],
            Listing::Lines,
            Duration::from_secs(30),
        )
        .expect("the long catalogue");
        assert_eq!(catalog.models().len(), 12000);
        assert_eq!(catalog.ids().last().copied(), Some("p/m11999"));
    }
}
