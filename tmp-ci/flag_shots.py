"""TEMPORARY: puts flags into the demo fixtures for before/after pictures.
Removed before the final commit."""
import pathlib
import re

TEST = "🏴\U000E0067\U000E0062\U000E0065\U000E006E\U000E0067\U000E007F"
SCOT = "🏴\U000E0067\U000E0062\U000E0073\U000E0063\U000E0074\U000E007F"
WALES = "🏴\U000E0067\U000E0062\U000E0077\U000E006C\U000E0073\U000E007F"
F = "🇦🇱🇦🇴🇦🇶"
ALL = f"{F} {TEST}{SCOT}{WALES}"


def edit(path, old, new, required=True):
    p = pathlib.Path(path)
    s = p.read_text(encoding="utf-8")
    if old not in s:
        assert not required, (path, old)
        return
    p.write_text(s.replace(old, new), encoding="utf-8", newline="\n")


# Chat titles and first names in every demo fixture: "names".
for p in [*pathlib.Path("src/ui/demo").rglob("*.rs"), pathlib.Path("src/ui/demos/groups_admin.rs")]:
    s = p.read_text(encoding="utf-8")
    s = re.sub(r'("(?:title|first_name)":")(?=[A-Z])', r"\g<1>🇦🇱 ", s)
    p.write_text(s, encoding="utf-8", newline="\n")

for p in ["src/ui/demo/mod.rs", "src/ui/forward.rs", "src/ui/composer/mod.rs"]:
    edit(p, "Hello from injected JSON.", f"Hello {ALL} from JSON.", required=False)
edit("src/ui/composer/mod.rs", "Got it — quoting you.", f"Flags {ALL}")
edit("src/ui/message_text/mod.rs", '"title":"A short story"', f'"title":"{F} A short story"')
edit("src/ui/message_text/mod.rs", '"site_name":"Example"', f'"site_name":"Example {F}"')
edit("src/ui/message_text/mod.rs", '"text":"Telegram-style link preview', f'"text":"{ALL} Telegram-style link preview')
edit("src/ui/reactions.rs", '"emoji":"👍"', '"emoji":"🇦🇱"')
edit("src/ui/story_editor/demo.rs", 'type_text("Golden hour")', f'type_text("{F} Golden")')

edit(
    "src/ui/demos/messages.rs",
    "    fn demo_ready_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {\n",
    """    fn demo_ready_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scene = std::env::var("FLAG_SCENE").unwrap_or_default();
        if scene != "" {
            if let Some(session) = self.demo_session.as_mut() {
                self.demo_ui.seq.store(session.last_seq, Ordering::SeqCst);
                apply_ready_reply(session, &self.demo_ui.sink, &self.demo_ui.seq);
            }
            match scene.as_str() {
                "panel" => {
                    self.open_media_panel(crate::ui::media_panel::PanelTab::Emoji, cx);
                    self.pickers.emoji_search_input.update(cx, |input, cx| {
                        input.set_value("flag: A", window, cx);
                        input.focus(window, cx);
                    });
                }
                "picker" => {
                    self.open_reaction_selector(ChatId(11), MessageId(101), point(px(500.), px(200.)), window, cx);
                    self.pickers.reaction_search_input.update(cx, |input, cx| {
                        input.set_value("flag: A", window, cx);
                    });
                }
                "toast" => self.set_note(StatusNote::info("Copied FLAGS")),
                "notification" => {
                    let account = self.notification_account(None);
                    let notification = quill::notify::OsNotification {
                        chat_id: ChatId(11),
                        message_id: Some(MessageId(101)),
                        topic_id: None,
                        title: "FLAGS Maya".to_string(),
                        body: "See you in FLAGS".to_string(),
                    };
                    self.show_custom_notification(&account, notification, None, None, false, true, cx);
                }
                "window" => self.open_chat_in_new_window(ChatId(11), window, cx),
                _ => {}
            }
            return;
        }
        if let Some(session) = self.demo_session.as_mut() {
            self.demo_ui.seq.store(session.last_seq, Ordering::SeqCst);
            apply_ready_link_preview(session, &self.demo_ui.sink, &self.demo_ui.seq);
            apply_ready_reactions(session, &self.demo_ui.sink, &self.demo_ui.seq);
        }
""".replace("FLAGS", F),
)
edit("src/ui/demos/messages.rs", 'input.set_value("sounds good", window, cx);', f'input.set_value("{ALL}", window, cx);')
edit(
    "src/ui/demos/messages.rs",
    "use crate::ui::composer::apply_ready_reply;\n",
    "use crate::ui::composer::apply_ready_reply;\nuse crate::ui::message_text::apply_ready_link_preview;\n",
)

edit("src/ui/demos/messages.rs", 'QuoteSelection::plain("Hello from injected JSON.", 0)', f'QuoteSelection::plain("{F} from JSON.", 0)')
edit("src/ui/demos/messages.rs", "quote.entities = vec![", "let _ = vec![")
edit("src/ui/demos/reaction_fixtures.rs", 'top: ["❤", "👍", "🔥",', 'top: ["🇦🇱", "🇦🇴", "🇦🇶",')
edit("src/ui/demos/messages.rs", 'self.open_reaction_selector(', 'crate::ui::demos::reaction_fixtures::seed_reaction_options(self.demo_session.as_mut().unwrap(), ChatId(11), MessageId(101));\n                    self.open_reaction_selector(')
edit("src/ui/demos/messages.rs", 'input.set_value("flag: A", window, cx);\n                    });\n                }\n                "toast"', 'input.set_value("", window, cx);\n                    });\n                }\n                "toast"')

edit("src/ui/groups/mod.rs", '"title":"Demo supergroup"', f'"title":"{F} Demo supergroup"')
