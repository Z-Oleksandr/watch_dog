use crate::config;

const UNNAMED: &str = "?";

/// Reads the name a process has now, which changes when it starts another
/// program in its place. Linux also lets a process rename itself.
#[cfg(target_os = "linux")]
pub fn current_name(pid: u32) -> Option<String> {
    std::fs::read(format!("/proc/{pid}/comm"))
        .ok()
        .map(|name| String::from_utf8_lossy(&name).into_owned())
}

/// Reads the name a process has now, which changes when it starts another
/// program in its place. Uses the file name of the program, as `sysinfo` does:
/// the system's own short name is cut after 31 bytes.
#[cfg(target_os = "macos")]
pub fn current_name(pid: u32) -> Option<String> {
    let path = libproc::proc_pid::pidpath(i32::try_from(pid).ok()?).ok()?;
    path.rsplit('/').next().map(str::to_string)
}

/// A process on Windows keeps its name for life.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn current_name(_pid: u32) -> Option<String> {
    None
}

/// Process names are chosen by whoever wrote the program, so characters that
/// could break, reorder or hide a line of text are dropped and the length is
/// bounded.
pub fn clean_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_layout_character(*c))
        .take(config::MAX_PROCESS_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        UNNAMED.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Characters without a shape of their own: line separators, text direction
/// marks, zero width characters, annotation marks and the byte order mark.
fn is_layout_character(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_control_and_direction_characters() {
        assert_eq!(clean_name("a\nb\u{1b}[31m\u{202E}c\u{2028}"), "ab[31mc");
    }

    #[test]
    fn long_names_are_cut_between_characters() {
        let name = "ü".repeat(config::MAX_PROCESS_NAME_CHARS + 10);
        assert_eq!(
            clean_name(&name).chars().count(),
            config::MAX_PROCESS_NAME_CHARS
        );
    }

    #[test]
    fn a_name_without_visible_characters_gets_a_placeholder() {
        assert_eq!(clean_name(" \n\u{200B}\u{2060}\u{00AD}"), UNNAMED);
    }
}
