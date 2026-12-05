//! Known default desktop meeting shortcuts. No assumption that a call is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallControl {
    pub name: &'static str,
    pub shortcut: &'static str,
}
pub fn end_control(executable: &str) -> Option<CallControl> {
    if ["teams.exe", "ms-teams.exe"]
        .iter()
        .any(|v| executable.eq_ignore_ascii_case(v))
    {
        Some(CallControl {
            name: "Teams: end call",
            shortcut: "Ctrl+Shift+H",
        })
    } else if executable.eq_ignore_ascii_case("zoom.exe") {
        Some(CallControl {
            name: "Zoom: leave meeting prompt",
            shortcut: "Alt+Q",
        })
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_only() {
        assert_eq!(
            end_control("MS-TEAMS.EXE").unwrap().shortcut,
            "Ctrl+Shift+H"
        );
        assert_eq!(end_control("Zoom.exe").unwrap().shortcut, "Alt+Q");
        assert!(end_control("chrome.exe").is_none());
    }
}
