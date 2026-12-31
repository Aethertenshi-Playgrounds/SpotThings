#[cfg(target_os = "linux")]
use std::collections::HashSet;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub exec: String,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    pub terminal: bool,
    pub desktop_id: String,
}

impl AppEntry {
    pub fn is_terminal_app(&self) -> bool {
        self.categories.iter().any(|c| c == "TerminalEmulator")
            || self.name.to_ascii_lowercase().contains("terminal")
    }
}

/// Parse an XDG `.desktop` entry file strictly inside `[Desktop Entry]`.
/// Ignores localized keys (e.g. `Name[fr]=...`), subsequent sections (e.g. `[Desktop Action ...]`),
/// non-Application entries, and entries marked `NoDisplay=true` or `Hidden=true`.
pub fn parse_desktop_entry(desktop_id: &str, content: &str) -> Option<AppEntry> {
    let mut in_main_section = false;
    let mut entry_type = None;
    let mut name = None;
    let mut generic_name = String::new();
    let mut comment = String::new();
    let mut exec = None;
    let mut keywords = Vec::new();
    let mut categories = Vec::new();
    let mut terminal = false;
    let mut no_display = false;
    let mut hidden = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_main_section {
                break;
            }
            in_main_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_main_section {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();

        match key {
            "Type" => entry_type = Some(value),
            "Name" => name = Some(value.to_owned()),
            "GenericName" => generic_name = value.to_owned(),
            "Comment" => comment = value.to_owned(),
            "Exec" => exec = Some(value.to_owned()),
            "Keywords" => {
                keywords = value
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            "Categories" => {
                categories = value
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            "Terminal" => terminal = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if entry_type != Some("Application") || no_display || hidden {
        return None;
    }

    let name = name.filter(|s| !s.is_empty())?;
    let exec = exec.filter(|s| !s.is_empty())?;

    Some(AppEntry {
        name,
        generic_name,
        comment,
        exec,
        keywords,
        categories,
        terminal,
        desktop_id: desktop_id.to_owned(),
    })
}

/// Split an XDG `Exec=` string into command + arguments, stripping field codes like `%u`, `%F`, etc.
pub fn clean_exec_args(exec: &str) -> Vec<String> {
    let mut raw_tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = exec.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            continue;
        }

        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                _ => current.push(ch),
            }
            continue;
        }

        match ch {
            '\'' => in_single = true,
            '"' => in_double = true,
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    raw_tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }

    if !current.is_empty() {
        raw_tokens.push(current);
    }

    let mut args = Vec::with_capacity(raw_tokens.len());
    for token in raw_tokens {
        if is_field_code(&token) {
            continue;
        }
        args.push(token.replace("%%", "%"));
    }
    args
}

fn is_field_code(token: &str) -> bool {
    matches!(
        token,
        "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%c" | "%k" | "%v" | "%m"
    )
}

/// Discover installed system applications from standard XDG `.desktop` directories.
pub fn discover_apps() -> Vec<AppEntry> {
    #[cfg(target_os = "linux")]
    {
        let mut dirs_to_scan = Vec::new();
        if let Some(home) = dirs::home_dir() {
            dirs_to_scan.push(home.join(".local/share/applications"));
            dirs_to_scan.push(home.join(".local/share/flatpak/exports/share/applications"));
        }
        dirs_to_scan.push(PathBuf::from("/usr/local/share/applications"));
        dirs_to_scan.push(PathBuf::from("/usr/share/applications"));
        dirs_to_scan.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
        dirs_to_scan.push(PathBuf::from("/var/lib/snapd/desktop/applications"));

        let mut seen = HashSet::new();
        let mut apps = Vec::new();

        for dir in dirs_to_scan {
            let Ok(read_dir) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in read_dir.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !seen.insert(file_name.to_owned()) {
                    continue;
                }
                let Ok(content) = fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(app) = parse_desktop_entry(file_name, &content) {
                    apps.push(app);
                }
            }
        }

        apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        apps
    }

    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_entry_ignoring_localized_and_actions() {
        let sample = "\
[Desktop Entry]
Name[af]=Terminaal
Name[fr]=Terminal (FR)
Name=Terminal
GenericName=System Terminal
Comment=Use the command line
Exec=velocitty %u
Keywords=shell;prompt;command;
Categories=System;TerminalEmulator;
Terminal=false
Type=Application

[Desktop Action new-window]
Name=New Window
Exec=velocitty --new-window
";
        let app = parse_desktop_entry("org.x.velocitty.desktop", sample).unwrap();
        assert_eq!(app.name, "Terminal");
        assert_eq!(app.generic_name, "System Terminal");
        assert_eq!(app.comment, "Use the command line");
        assert_eq!(app.exec, "velocitty %u");
        assert_eq!(app.keywords, vec!["shell", "prompt", "command"]);
        assert!(app.is_terminal_app());
        assert!(!app.terminal);
    }

    #[test]
    fn skips_hidden_and_nodisplay_entries() {
        let no_display = "\
[Desktop Entry]
Type=Application
Name=Internal Tool
Exec=/usr/bin/internal
NoDisplay=true
";
        assert!(parse_desktop_entry("internal.desktop", no_display).is_none());

        let hidden = "\
[Desktop Entry]
Type=Application
Name=Old Tool
Exec=/usr/bin/old
Hidden=true
";
        assert!(parse_desktop_entry("old.desktop", hidden).is_none());
    }

    #[test]
    fn cleans_exec_quotes_and_field_codes() {
        let args = clean_exec_args(r#""/opt/My App/bin/app" --profile='Work Space' %U %f 100%%"#);
        assert_eq!(
            args,
            vec!["/opt/My App/bin/app", "--profile=Work Space", "100%"]
        );
    }
}
