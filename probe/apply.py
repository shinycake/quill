# Wire the probe into a checkout (the fix branch or main).
import pathlib, sys
root = pathlib.Path(sys.argv[1])
def sub(path, old, new):
    p = root / path
    s = p.read_text(encoding="utf-8")
    assert s.count(old) == 1, (path, old)
    p.write_text(s.replace(old, new), encoding="utf-8", newline="\n")
sub("src/ui/notify_windows/mod.rs", "mod popup;\n", "mod popup;\npub(in crate::ui) mod probe;\n")
sub("src/ui/app_demo.rs", "        super::display_events::install(&mut app, window, cx);\n",
    "        super::display_events::install(&mut app, window, cx);\n"
    "        if std::env::var_os(\"QUILL_NOTIFY_PROBE\").is_some() {\n"
    "            super::notify_windows::probe::start(window, cx);\n        }\n")
