use std::process::Command;

pub fn close_window() -> Result<(), String> {
    dispatch("hl.dsp.window.close()")
}

pub fn go_to_workspace(number: usize) -> Result<(), String> {
    dispatch(&format!("hl.dsp.focus({{ workspace = {number} }})"))
}

pub fn go_to_window(classes: &[String]) -> Result<(), String> {
    dispatch(&format!(
        "hl.dsp.focus({{ window = {} }})",
        window_selector(classes)
    ))
    .map_err(|e| {
        if e.ends_with("window not found") {
            "it is not open".to_owned()
        } else {
            e
        }
    })
}

/// A Lua string that matches any of the window classes, ignoring case.
fn window_selector(classes: &[String]) -> String {
    let classes: Vec<String> = classes.iter().map(|class| escape(class)).collect();
    format!("[[class:(?i)({})]]", classes.join("|"))
}

// Also escapes `]`, so a class can't end the Lua string early
fn escape(class: &str) -> String {
    let mut escaped = String::new();
    for c in class.chars() {
        if c.is_ascii() && !c.is_ascii_alphanumeric() && c != '_' {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

fn dispatch(action: &str) -> Result<(), String> {
    let output = Command::new("hyprctl")
        .args(["dispatch", action])
        .output()
        .map_err(|e| format!("could not run hyprctl: {e}"))?;
    // The exit code is 0 even when the window was not found
    match String::from_utf8_lossy(&output.stdout).trim() {
        "ok" => Ok(()),
        "" => Err(format!("hyprctl ended with {}", output.status)),
        answer => Err(answer.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_windows_by_any_of_their_classes() {
        let classes = ["element-desktop", "Element"].map(str::to_owned);
        assert_eq!(
            window_selector(&classes),
            r"[[class:(?i)(element\-desktop|Element)]]"
        );
    }

    #[test]
    fn classes_cannot_end_the_lua_string() {
        let classes = ["a]] .. b".to_owned()];
        assert_eq!(window_selector(&classes), r"[[class:(?i)(a\]\]\ \.\.\ b)]]");
    }
}
