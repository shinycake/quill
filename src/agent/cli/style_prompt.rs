//! The prompt Settings › Appearance › Custom Style copies: pasted into an AI
//! agent, it has the agent fetch the style skill built into this Quill and
//! ask what the person wants before writing anything.

use super::connect;

/// The prompt for this computer's Quill.
pub fn style_setup_prompt() -> String {
    let windows = cfg!(windows);
    let (_, cli) = super::executables(windows);
    compose(&cli, windows)
}

/// The prompt, with `cli` as the `quill agent` executable.
fn compose(cli: &str, windows: bool) -> String {
    let lines = |out: &mut String, rest: &'static str| {
        for (shell, line) in connect::command_lines(cli, windows, rest) {
            match shell {
                "" => out.push_str(&format!("   {line}\n")),
                _ => out.push_str(&format!("   {shell}: {line}\n")),
            }
        }
    };
    let mut out = String::from(
        "Help me make a style for Quill, the Telegram desktop app on this \
         computer. A style is a .quill-style file that sets how Quill looks: \
         sizes, spacing, corners, bubbles, menus and the chat list's bars.\n\n\
         1. Quill brings the skill for this with it, along with the guide of \
         my version. Print it and read both before you write anything:\n",
    );
    lines(&mut out, "agent install-style-skill --print");
    out.push_str("   Or save the two files into a folder of yours and read them there:\n");
    lines(&mut out, "agent install-style-skill --dir quill-style");
    out.push_str(
        "\n2. Ask me what I want first, a few questions at a time, and wait \
         for my answers:\n   \
         - Classic or Floating as the base\n   \
         - roomy or dense, and whether I use Compact mode\n   \
         - how round corners should be\n   \
         - the Chats / Contacts / Calls bar: as usual, icons only or hidden, \
         and its corners\n   \
         - how message bubbles should look\n   \
         - glass effects, colors and wallpaper. A style file cannot set \
         these; say where I set them in Quill.\n\n\
         3. Write the file and check it, until there are no notes you did not \
         intend:\n",
    );
    lines(&mut out, "agent check-style mine.quill-style");
    out.push_str(
        "\n4. Tell me to import it in Settings > Appearance > Custom Style. \
         To change it, I press Show the file there and give you the path; \
         Quill shows each saved change when I go back to it.\n\n\
         None of these commands need Agent access. Do not ask me to turn it \
         on.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::cli::flags;

    #[test]
    fn every_command_in_the_prompt_is_one_quill_has() {
        let prompt = compose("quill", false);
        let commands: Vec<&str> = prompt
            .split("quill agent ")
            .skip(1)
            .filter_map(|rest| rest.split_whitespace().next())
            .collect();
        assert!(commands.contains(&"install-style-skill"));
        assert!(commands.contains(&"check-style"));
        for command in commands {
            assert!(flags::builtin_help(command).is_some(), "{command}");
        }
    }
}
