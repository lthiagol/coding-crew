//! raul's configuration: the `[raul]` table of `config.toml`.
//!
//! The file is the flow's too, under `~/.config/coding-crew/`, and hugo reads
//! it at launch. raul reads its own table at startup, and writes the defaults
//! when the file is absent, as hugo does. A file raul cannot use does not stop
//! it: raul starts on the defaults, and the one line that names the error and
//! then the file is shown. A typo never draws the wrong palette without a word.
//!
//! The precedence is a flag, then the environment, then the file, then the
//! defaults. A flag or the environment that names nothing raul draws is
//! refused. The file's values are checked whether or not a flag beats them.

use std::fs;
use std::path::Path;

use anyhow::{Result, anyhow};
use coding_crew_core::config::{Config, ConfigFile, Raul, config_path, home_at};
use coding_crew_theme::{IconSet, Preset, Theme, theme_of};

use crate::backlog::{Key as BacklogKey, Order as BacklogOrder};
use crate::tasks::{Key, Order};

/// The file a value is named by, in a message.
const FILE: &str = "config.toml";

/// The look and the Tasks order a window starts with.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub theme: Theme,
    pub icons: IconSet,
    pub order: Order,
    pub backlog_order: BacklogOrder,
    /// The one line that names what the file holds and raul could not use,
    /// and what it starts with instead. `None` when the file is usable.
    pub problem: Option<String>,
}

/// raul's table as read at startup, and the reason it could not be used.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub raul: Raul,
    /// Whether the file names `[raul.tasks] sort`. A file that names none
    /// opens the Tasks tab in the default order.
    pub names_sort: bool,
    /// Whether the file names `[raul.backlog] sort`. A file that names none
    /// opens the Backlog tab in the default order.
    pub names_backlog_sort: bool,
    /// The file could not be read, created or parsed: the table is the
    /// defaults, and this is the line that says why.
    pub problem: Option<String>,
}

/// raul's table under `home`, read at startup. The defaults are written first
/// when the file is absent. No home means there is nowhere to read from: the
/// defaults. A file that cannot be read is not written over: the defaults are
/// used, and the problem is kept with them.
pub fn load(home: Option<&Path>) -> Loaded {
    let Some(home) = home else {
        return Loaded {
            raul: Raul::default(),
            names_sort: false,
            names_backlog_sort: false,
            problem: None,
        };
    };
    match read(home) {
        Ok((raul, names_sort, names_backlog_sort)) => Loaded {
            raul,
            names_sort,
            names_backlog_sort,
            problem: None,
        },
        Err(error) => Loaded {
            raul: Raul::default(),
            names_sort: false,
            names_backlog_sort: false,
            problem: Some(format!("{error:#}")),
        },
    }
}

/// raul's table in the file under `home`, after the file is created when it
/// is absent, and whether the file names a sort. The reason leads and the path
/// follows it: the notice row cuts a line at the window's width, and a long
/// home folder must not push the reason out.
fn read(home: &Path) -> Result<(Raul, bool, bool)> {
    let path = config_path(home);
    let file = open_file(home, &path).map_err(|error| anyhow!("{error}"))?;
    Ok((
        file.config().raul.clone(),
        file.assigns("raul.tasks", "sort"),
        file.assigns("raul.backlog", "sort"),
    ))
}

/// The defaults raul writes when the file is absent: the flow's defaults,
/// with no `[raul.tasks] sort` key, so the Tasks tab opens in its default
/// order. A file that names a key, the id among them, keeps its own.
fn default_file() -> String {
    without_tasks_sort(&Config::default().to_toml())
}

/// Remove the `sort` key of the `[raul.tasks]` table from `text`, and nothing
/// else. Anchored on the table's header so a sort in another table is kept;
/// exactly one key must be removed.
fn without_tasks_sort(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tasks = false;
    let mut removed = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_tasks = trimmed == "[raul.tasks]";
        }
        let key = line.split_once('=').map(|(key, _)| key.trim());
        if in_tasks && key == Some("sort") {
            removed += 1;
            continue;
        }
        out.push_str(line);
    }
    assert_eq!(removed, 1, "core's defaults name [raul.tasks] sort once");
    out
}

/// The configuration file at `path` under `home`, open for reading and
/// saving. The defaults are written when the file is absent. The reason leads
/// and the path follows it, as `read` says.
pub fn open_file(home: &Path, path: &Path) -> Result<ConfigFile, String> {
    let dir = home_at(home);
    fs::create_dir_all(&dir).map_err(|error| format!("{error} · creating {}", dir.display()))?;
    if path.symlink_metadata().is_err() {
        Config::write_text(path, &default_file())
            .map_err(|error| format!("{error} · {}", path.display()))?;
    }
    ConfigFile::open(path).map_err(|error| format!("{error} · {}", path.display()))
}

/// The look and the Tasks order in force.
///
/// The theme is the flag's, then the file's. The icon set is the flag's, then
/// the environment's (`env`, the variable's value), then the file's. A value
/// in the file that raul cannot use is named in `problem` and replaced by its
/// default, so the rest of the file still applies. The file's values are
/// checked even when a flag beats them.
///
/// A theme is named by a word: one of the presets, or a theme file under the
/// tool's configuration home. A file that cannot be read is named with the
/// file and the error, and the default preset is used.
pub fn resolve(
    theme: Option<&str>,
    icons: Option<&str>,
    env: Option<&str>,
    loaded: &Loaded,
    home: Option<&Path>,
) -> Result<Look> {
    let raul = &loaded.raul;
    let mut problems: Vec<String> = loaded.problem.iter().cloned().collect();
    let file_theme = match theme_of(home, &raul.theme) {
        Ok(theme) => theme,
        Err(error) => {
            problems.push(format!("{FILE} [raul] theme: {}", error.line()));
            Theme::preset(Preset::Dark)
        }
    };
    let theme = match theme {
        // The flag is explicit: a theme it cannot use is refused, and the
        // tool says why. A value in the file is a setting: a value that
        // cannot be used is named above, and the default preset is used.
        Some(name) => theme_of(home, name).map_err(|error| anyhow!("{}", error.line()))?,
        None => file_theme,
    };
    let file_icons = match icon_set_in_file(&raul.icons) {
        Ok(_) => Some(raul.icons.as_str()),
        Err(error) => {
            problems.push(error.to_string());
            None
        }
    };
    // A file that names no sort opens the Tasks tab in the default order; a
    // key it names that raul cannot use is named, and the default is used.
    let key = if loaded.names_sort {
        match key_in_file(&raul.tasks.sort) {
            Ok(key) => key,
            Err(error) => {
                problems.push(error.to_string());
                Order::default().key
            }
        }
    } else {
        Order::default().key
    };
    let backlog_key = if loaded.names_backlog_sort {
        match backlog_key_in_file(&raul.backlog.sort) {
            Ok(key) => key,
            Err(error) => {
                problems.push(error.to_string());
                BacklogKey::default()
            }
        }
    } else {
        BacklogKey::default()
    };
    let icons = IconSet::choose(icons, env, file_icons).map_err(|error| anyhow!("{error}"))?;
    Ok(Look {
        theme,
        icons,
        order: Order {
            key,
            reverse: raul.tasks.reverse,
        },
        backlog_order: BacklogOrder {
            key: backlog_key,
            reverse: raul.backlog.reverse,
        },
        problem: (!problems.is_empty()).then(|| problems.join("; ")),
    })
}

fn icon_set_in_file(name: &str) -> Result<IconSet> {
    IconSet::from_name(name).ok_or_else(|| {
        let names: Vec<&str> = IconSet::ALL.iter().map(|set| set.name()).collect();
        anyhow!(
            "{FILE} [raul] icons: unknown icon set {name}: the sets are {}",
            names.join(", ")
        )
    })
}

fn key_in_file(name: &str) -> Result<Key> {
    Key::from_name(name).ok_or_else(|| {
        let names: Vec<&str> = Key::ALL.iter().map(|key| key.name()).collect();
        anyhow!(
            "{FILE} [raul.tasks] sort: unknown key {name}: the keys are {}",
            names.join(", ")
        )
    })
}

fn backlog_key_in_file(name: &str) -> Result<BacklogKey> {
    BacklogKey::from_name(name).ok_or_else(|| {
        let names: Vec<&str> = BacklogKey::ALL.iter().map(|key| key.name()).collect();
        anyhow!(
            "{FILE} [raul.backlog] sort: unknown key {name}: the keys are {}",
            names.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use coding_crew_core::config::{CONFIG_FILE, Config, RaulBacklog, RaulTasks};
    use ratatui::style::Color;

    use super::*;

    /// A scratch home, removed when the guard drops.
    fn scratch_home(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let scratch = tempfile::Builder::new()
            .prefix(&format!("raul-config-{name}-"))
            .tempdir()
            .expect("a scratch home");
        let home = scratch.path().to_path_buf();
        (scratch, home)
    }

    /// A table whose file names the sort given.
    fn with_raul(theme: &str, icons: &str, sort: &str, reverse: bool) -> Loaded {
        Loaded {
            raul: Raul {
                theme: theme.to_string(),
                icons: icons.to_string(),
                tasks: RaulTasks {
                    sort: sort.to_string(),
                    reverse,
                },
                backlog: RaulBacklog::default(),
            },
            names_sort: true,
            names_backlog_sort: false,
            problem: None,
        }
    }

    /// A table whose file names no sort: the word in it is the one a file
    /// that leaves the key out loads with.
    fn without_sort(theme: &str, icons: &str, reverse: bool) -> Loaded {
        Loaded {
            raul: Raul {
                theme: theme.to_string(),
                icons: icons.to_string(),
                tasks: RaulTasks {
                    sort: "id".to_string(),
                    reverse,
                },
                backlog: RaulBacklog::default(),
            },
            names_sort: false,
            names_backlog_sort: false,
            problem: None,
        }
    }

    /// A table whose file names the Backlog sort given.
    fn with_backlog(sort: &str, reverse: bool) -> Loaded {
        let mut loaded = without_sort("dark", "nerd", false);
        loaded.raul.backlog = RaulBacklog {
            sort: sort.to_string(),
            reverse,
        };
        loaded.names_backlog_sort = true;
        loaded
    }

    #[test]
    fn the_defaults_are_the_look_without_a_flag_or_a_file() {
        let look = resolve(None, None, None, &without_sort("dark", "nerd", false), None)
            .expect("the look");
        assert_eq!(
            look,
            Look {
                theme: Theme::preset(Preset::Dark),
                icons: IconSet::Nerd,
                order: Order::default(),
                backlog_order: BacklogOrder::default(),
                problem: None,
            }
        );
    }

    #[test]
    fn the_flag_beats_the_file_for_the_theme() {
        let raul = with_raul("dracula", "nerd", "id", false);
        let look = resolve(Some("nord"), None, None, &raul, None).expect("the look");
        assert_eq!(look.theme, Theme::preset(Preset::Nord));
        let look = resolve(None, None, None, &raul, None).expect("the look");
        assert_eq!(look.theme, Theme::preset(Preset::Dracula));
    }

    #[test]
    fn the_flag_beats_the_environment_and_the_environment_beats_the_file() {
        let raul = with_raul("dark", "nerd", "id", false);
        let flag = resolve(None, Some("unicode"), Some("nerd"), &raul, None).expect("the look");
        assert_eq!(flag.icons, IconSet::Unicode);
        let env = resolve(None, None, Some("unicode"), &raul, None).expect("the look");
        assert_eq!(env.icons, IconSet::Unicode);
        let file = with_raul("dark", "unicode", "id", false);
        let file = resolve(None, None, None, &file, None).expect("the look");
        assert_eq!(file.icons, IconSet::Unicode);
        let empty = resolve(None, None, Some(""), &raul, None).expect("the look");
        assert_eq!(empty.icons, IconSet::Nerd, "an empty variable is unset");
    }

    #[test]
    fn the_file_sets_the_tasks_order() {
        let raul = with_raul("dark", "nerd", "created", true);
        let look = resolve(None, None, None, &raul, None).expect("the look");
        assert_eq!(
            look.order,
            Order {
                key: Key::Created,
                reverse: true,
            }
        );
    }

    #[test]
    fn the_tasks_tab_starts_sorted_by_status_when_the_file_names_no_sort() {
        // The default order is the status: a file that names no sort opens
        // the Tasks tab on it, in whatever form the file leaves the key out.
        // A file that names a sort opens in the order it names.
        let (_scratch, home) = scratch_home("no-sort");
        fs::create_dir_all(home_at(&home)).expect("the home");
        let path = config_path(&home);
        let text = Config::default().to_toml();
        let named_and_ordered = |text: &str| {
            fs::write(&path, text).expect("the file");
            let loaded = load(Some(&home));
            let look = resolve(None, None, None, &loaded, None).expect("the look");
            assert_eq!(look.problem, None, "{text}");
            (loaded.names_sort, look.order)
        };
        assert_eq!(Order::default().key, Key::Status);
        // No `[raul]` table at all.
        let old = &text[..text.find("# raul's own settings").expect("the table")];
        assert_eq!(named_and_ordered(old), (false, Order::default()));
        // The table, and no sort in it.
        let table = text.replace("sort = \"id\"\n", "");
        assert_eq!(named_and_ordered(&table), (false, Order::default()));
        // The reverse is still the file's own.
        let reversed = table.replace("reverse = false", "reverse = true");
        assert_eq!(
            named_and_ordered(&reversed),
            (
                false,
                Order {
                    key: Key::Status,
                    reverse: true
                }
            )
        );
        // A file that names the sort opens in the order it names, the id
        // among them.
        assert_eq!(
            named_and_ordered(&text),
            (
                true,
                Order {
                    key: Key::Id,
                    reverse: false
                }
            )
        );
        // Written dotted or inline, the key is named all the same.
        let without = text.replace("[raul.tasks]\nsort = \"id\"\nreverse = false\n", "");
        let dotted = without.replace(
            "icons = \"nerd\"\n",
            "icons = \"nerd\"\ntasks.sort = \"created\"\ntasks.reverse = false\n",
        );
        assert_eq!(
            named_and_ordered(&dotted),
            (
                true,
                Order {
                    key: Key::Created,
                    reverse: false
                }
            )
        );
        let inline = without.replace(
            "icons = \"nerd\"\n",
            "icons = \"nerd\"\ntasks = { sort = \"effort\", reverse = true }\n",
        );
        assert_eq!(
            named_and_ordered(&inline),
            (
                true,
                Order {
                    key: Key::Effort,
                    reverse: true
                }
            )
        );
    }

    #[test]
    fn a_value_raul_cannot_use_is_named_even_when_a_flag_beats_it() {
        // The flag still beats the file's theme, and the bad value is named
        // beside the look raul starts with.
        let theme = resolve(
            Some("nord"),
            None,
            None,
            &with_raul("mocha", "nerd", "id", false),
            None,
        )
        .expect("the look");
        assert_eq!(theme.theme, Theme::preset(Preset::Nord));
        let text = theme.problem.expect("the named value");
        assert!(
            text.contains(FILE) && text.contains("[raul] theme"),
            "{text}"
        );
        assert!(text.contains("mocha") && text.contains("nord"), "{text}");

        let icons = resolve(
            None,
            Some("unicode"),
            None,
            &with_raul("dark", "emoji", "id", false),
            None,
        )
        .expect("the look");
        assert_eq!(icons.icons, IconSet::Unicode);
        let text = icons.problem.expect("the named value");
        assert!(
            text.contains("[raul] icons") && text.contains("emoji"),
            "{text}"
        );

        let sort = resolve(
            None,
            None,
            None,
            &with_raul("dark", "nerd", "colour", false),
            None,
        )
        .expect("the look");
        assert_eq!(sort.order.key, Order::default().key);
        let text = sort.problem.expect("the named value");
        assert!(
            text.contains("[raul.tasks] sort") && text.contains("colour"),
            "{text}"
        );
        assert!(text.contains("created"), "{text}");
    }

    #[test]
    fn a_bad_value_falls_back_alone_and_the_rest_of_the_file_applies() {
        let raul = with_raul("mocha", "nerd", "created", true);
        let look = resolve(None, None, None, &raul, None).expect("the look");
        assert_eq!(look.theme, Theme::preset(Preset::Dark));
        assert_eq!(
            look.order,
            Order {
                key: Key::Created,
                reverse: true,
            }
        );
        let text = look.problem.expect("the named value");
        assert!(text.contains("[raul] theme"), "{text}");
        assert!(!text.contains("sort"), "{text}");
    }

    #[test]
    fn a_problem_found_at_load_is_kept_on_the_look() {
        let loaded = Loaded {
            raul: Raul::default(),
            names_sort: false,
            names_backlog_sort: false,
            problem: Some("config.toml: syntax error".to_string()),
        };
        let look = resolve(None, None, None, &loaded, None).expect("the look");
        assert_eq!(look.theme, Theme::preset(Preset::Dark));
        assert_eq!(look.problem.as_deref(), Some("config.toml: syntax error"));
    }

    /// A theme file under a home, written with the text given.
    fn write_theme(home: &std::path::Path, name: &str, text: &str) -> std::path::PathBuf {
        let dir = coding_crew_theme::themes_dir(home);
        fs::create_dir_all(&dir).expect("the themes folder");
        let path = dir.join(format!("{name}.toml"));
        fs::write(&path, text).expect("the theme file");
        path
    }

    /// A theme file with every slot in it, each a colour of its own.
    fn theme_text() -> String {
        let mut text = String::from("[colors]\n");
        for (index, slot) in coding_crew_theme::Slot::ALL.iter().enumerate() {
            let value = (index * 10) as u8;
            text.push_str(&format!(
                "{} = \"#{value:02x}{value:02x}{value:02x}\"\n",
                slot.name()
            ));
        }
        text
    }

    #[test]
    fn a_theme_file_is_used_by_its_name() {
        let (_scratch, home) = scratch_home("theme-file");
        write_theme(&home, "mine", &theme_text());
        // The file's own colours are the theme's.
        let raul = with_raul("mine", "nerd", "id", false);
        let look = resolve(None, None, None, &raul, Some(&home)).expect("the look");
        assert_eq!(look.problem, None, "{:?}", look.problem);
        assert_eq!(
            look.theme.preset, None,
            "a theme file is none of the presets"
        );
        assert_eq!(
            look.theme.text.normal.fg,
            Some(Color::Rgb(90, 90, 90)),
            "the file's own colour paints the text"
        );
        // The flag names it too.
        let look = resolve(Some("mine"), None, None, &raul, Some(&home)).expect("the look");
        assert_eq!(look.theme.preset, None);
    }

    #[test]
    fn a_theme_file_that_cannot_be_read_is_named_and_the_default_is_used() {
        let (_scratch, home) = scratch_home("theme-broken");
        let path = write_theme(&home, "broken", "[colors]\nchrome.title = \"#000000\"\n");
        let raul = with_raul("broken", "nerd", "id", false);
        let look = resolve(None, None, None, &raul, Some(&home)).expect("the look");
        assert_eq!(
            look.theme,
            Theme::preset(Preset::Dark),
            "the default preset is used"
        );
        let text = look.problem.expect("the named file");
        assert!(text.contains("[raul] theme"), "{text}");
        assert!(text.contains(&*path.to_string_lossy()), "{text}");
        assert!(text.contains("chrome.tab_active"), "{text}");
        // The flag is explicit: a theme it cannot use is refused.
        let error = resolve(Some("broken"), None, None, &raul, Some(&home))
            .expect_err("the flag names a theme that cannot be read");
        assert!(error.to_string().contains("broken"), "{error}");
    }

    #[test]
    fn every_name_the_file_may_hold_is_one_raul_uses() {
        for preset in Preset::ALL {
            let raul = with_raul(preset.name(), "nerd", "id", false);
            let look = resolve(None, None, None, &raul, None).expect("the look");
            assert_eq!(look.problem, None, "{}", preset.name());
        }
        for key in Key::ALL {
            let raul = with_raul("dark", "nerd", key.name(), false);
            let look = resolve(None, None, None, &raul, None).expect("the key");
            assert_eq!(look.order.key, key);
            assert_eq!(look.problem, None, "{}", key.name());
        }
    }

    #[test]
    fn an_old_file_without_the_table_starts_with_the_defaults() {
        // The file predates `[raul]`: it loads with the defaults, and it is
        // not rewritten to add the table.
        let (_scratch, home) = scratch_home("old");
        let text = Config::default().to_toml();
        let old = &text[..text.find("# raul's own settings").expect("the table")];
        fs::create_dir_all(home_at(&home)).expect("the home");
        fs::write(config_path(&home), old).expect("the old file");
        assert_eq!(
            load(Some(&home)),
            Loaded {
                raul: Raul::default(),
                names_sort: false,
                names_backlog_sort: false,
                problem: None,
            }
        );
        assert_eq!(
            fs::read_to_string(config_path(&home)).expect("the file"),
            old
        );
    }

    #[test]
    fn an_absent_file_is_created_without_a_sort_so_the_tasks_tab_opens_on_status() {
        // The file raul writes has no `[raul.tasks] sort`, so the window opens
        // in the default order; a file that names a key keeps its own.
        let (_scratch, home) = scratch_home("absent");
        let loaded = load(Some(&home));
        assert_eq!(
            loaded,
            Loaded {
                raul: Raul::default(),
                names_sort: false,
                names_backlog_sort: false,
                problem: None,
            }
        );
        let look = resolve(None, None, None, &loaded, None).expect("the look");
        assert_eq!(look.order.key, Key::Status);
        let text = fs::read_to_string(config_path(&home)).expect("the file");
        assert_eq!(text, default_file());
        assert!(!text.contains("sort = "), "{text}");
    }

    #[test]
    fn default_file_removes_only_the_tasks_sort_key() {
        // Core's defaults with a sort in another table: only the
        // `[raul.tasks] sort` line is removed.
        let mut text = Config::default().to_toml();
        text.push_str("\n[other]\nsort = \"id\"\n");
        let without = without_tasks_sort(&text);
        assert!(
            without.contains("[raul.tasks]\nreverse = false"),
            "{without}"
        );
        assert!(!without.contains("[raul.tasks]\nsort"), "{without}");
        assert!(without.contains("[other]\nsort = \"id\""), "{without}");
        assert_eq!(text.lines().count() - without.lines().count(), 1);
    }

    #[test]
    fn no_home_is_the_defaults_and_nothing_is_written() {
        assert_eq!(
            load(None),
            Loaded {
                raul: Raul::default(),
                names_sort: false,
                names_backlog_sort: false,
                problem: None,
            }
        );
    }

    #[test]
    fn a_file_that_does_not_parse_is_named_with_its_path() {
        // raul starts on the defaults and names the file. The broken file is
        // left as it is: it is the human's to mend. The reason leads and the
        // path follows it, so a long home folder cannot push the reason out.
        let (_scratch, home) = scratch_home("broken");
        fs::create_dir_all(home_at(&home)).expect("the home");
        let broken = "round_limit = \n";
        fs::write(config_path(&home), broken).expect("a broken file");
        let loaded = load(Some(&home));
        assert_eq!(loaded.raul, Raul::default());
        let text = loaded.problem.expect("the named file");
        let (reason, path) = text.split_once(" · ").expect("the reason, then the path");
        assert!(reason.contains("syntax error"), "{text}");
        assert!(path.contains(CONFIG_FILE), "{text}");
        assert!(!text.contains('\n'), "the problem is one line: {text}");
        assert_eq!(
            fs::read_to_string(config_path(&home)).expect("the file"),
            broken,
            "the broken file is not written over"
        );
    }

    #[test]
    fn a_home_that_cannot_hold_the_folder_is_named_and_the_defaults_are_used() {
        // `.config` is a file, so the configuration folder cannot be made. The
        // reason leads and the folder follows it.
        let (_scratch, home) = scratch_home("unwritable");
        fs::write(home.join(".config"), "").expect("a file where the folder goes");
        let loaded = load(Some(&home));
        assert_eq!(loaded.raul, Raul::default());
        let text = loaded.problem.expect("the named folder");
        let (reason, folder) = text
            .split_once(" · creating ")
            .expect("the reason, then the folder");
        assert!(!reason.is_empty(), "{text}");
        assert!(folder.contains("coding-crew"), "{text}");
        assert!(!text.contains('\n'), "the problem is one line: {text}");
    }
    #[test]
    fn the_file_sets_the_backlog_order() {
        let loaded = with_backlog("created", true);
        let look = resolve(None, None, None, &loaded, None).expect("the look");
        assert_eq!(
            look.backlog_order,
            BacklogOrder {
                key: BacklogKey::Created,
                reverse: true,
            }
        );
        assert_eq!(look.problem, None);
    }

    #[test]
    fn the_backlog_tab_starts_sorted_by_state_when_the_file_names_no_sort() {
        // A file that names no `[raul.backlog] sort` opens the Backlog in the
        // state order, its reverse still the file's own; a file that names a
        // key keeps it.
        let (_scratch, home) = scratch_home("backlog-no-sort");
        fs::create_dir_all(home_at(&home)).expect("the home");
        let path = config_path(&home);
        let text = Config::default().to_toml();
        let named_and_ordered = |text: &str| {
            fs::write(&path, text).expect("the file");
            let loaded = load(Some(&home));
            let look = resolve(None, None, None, &loaded, None).expect("the look");
            assert_eq!(look.problem, None, "{text}");
            (loaded.names_backlog_sort, look.backlog_order)
        };
        assert_eq!(BacklogOrder::default().key, BacklogKey::State);
        // No `[raul]` table at all.
        let old = &text[..text.find("# raul's own settings").expect("the table")];
        assert_eq!(named_and_ordered(old), (false, BacklogOrder::default()));
        // The table, and no backlog sort in it: core's defaults leave the
        // state sort out.
        assert_eq!(named_and_ordered(&text), (false, BacklogOrder::default()));
        // The reverse is still the file's own.
        let reversed = text.replace(
            "[raul.backlog]\nreverse = false",
            "[raul.backlog]\nreverse = true",
        );
        assert_eq!(
            named_and_ordered(&reversed),
            (
                false,
                BacklogOrder {
                    key: BacklogKey::State,
                    reverse: true,
                }
            )
        );
        // A file that names the sort opens in the order it names.
        let named = text.replace(
            "[raul.backlog]\nreverse = false",
            "[raul.backlog]\nsort = \"kind\"\nreverse = false",
        );
        assert_eq!(
            named_and_ordered(&named),
            (
                true,
                BacklogOrder {
                    key: BacklogKey::Kind,
                    reverse: false,
                }
            )
        );
        // Written dotted or inline under `[raul]`, the key is named all the
        // same.
        let head = &text[..text
            .find("# The order the Tasks tab opens in")
            .expect("the tables")];
        let dotted = format!(
            "{head}tasks.sort = \"id\"\ntasks.reverse = false\nbacklog.sort = \"updated\"\nbacklog.reverse = true\n"
        );
        assert_eq!(
            named_and_ordered(&dotted),
            (
                true,
                BacklogOrder {
                    key: BacklogKey::Updated,
                    reverse: true,
                }
            )
        );
        let inline = format!(
            "{head}tasks = {{ sort = \"id\", reverse = false }}\nbacklog = {{ sort = \"kind\", reverse = true }}\n"
        );
        assert_eq!(
            named_and_ordered(&inline),
            (
                true,
                BacklogOrder {
                    key: BacklogKey::Kind,
                    reverse: true,
                }
            )
        );
    }

    #[test]
    fn an_unknown_backlog_sort_is_named_and_the_default_is_used() {
        let loaded = with_backlog("colour", false);
        let look = resolve(None, None, None, &loaded, None).expect("the look");
        assert_eq!(look.backlog_order.key, BacklogKey::State);
        let text = look.problem.expect("the named value");
        assert!(
            text.contains("[raul.backlog] sort") && text.contains("colour"),
            "{text}"
        );
        assert!(text.contains("kind") && text.contains("state"), "{text}");
        // The rest of the file still applies.
        let mut loaded = with_backlog("colour", true);
        loaded.raul.tasks.sort = "created".to_string();
        loaded.names_sort = true;
        let look = resolve(None, None, None, &loaded, None).expect("the look");
        assert_eq!(look.backlog_order.key, BacklogKey::State);
        assert!(look.backlog_order.reverse);
        assert_eq!(look.order.key, Key::Created);
    }

    #[test]
    fn a_fresh_file_leaves_both_sort_keys_out() {
        let (_scratch, home) = scratch_home("fresh-sorts");
        let loaded = load(Some(&home));
        assert!(!loaded.names_sort);
        assert!(!loaded.names_backlog_sort);
        let text = fs::read_to_string(config_path(&home)).expect("the file");
        assert!(text.contains("[raul.tasks]"), "{text}");
        assert!(text.contains("[raul.backlog]"), "{text}");
        assert!(!text.contains("sort = "), "{text}");
    }
}
