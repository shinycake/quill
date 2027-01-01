#![cfg(test)]
#![cfg(feature = "demo-capture")]
//! The folder editor's Save waits for the folder to load: saving the blank
//! form would send an empty spec over the real folder (sweep 09-104).

use crate::ui::app::QuillApp;
use crate::ui::dialogs::{FolderEditorDialog, FolderLoad};
use crate::ui::screenshot_demo::ScreenshotDemo;
use crate::ui::shell::QuillShell;
use crate::ui::test_act::ActAsMain as _;
use gpui_kit::component::Root;
use gpui_kit::{AppContext, TestAppContext, px, size};

#[gpui_kit::test]
fn save_does_nothing_while_the_folder_is_loading(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1000.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("app");
    let mut vcx = gpui_kit::VisualTestContext::from_window(handle.into(), cx);
    app.act_in(&mut vcx, |app, window, cx| {
        let load = FolderLoad::Loading(quill::ids::RequestId(7));
        let dialog = FolderEditorDialog::new(window, cx, Some(5), load.clone());
        assert_eq!(dialog.load, load, "an existing folder is fetched first");
        app.folders.editor = Some(dialog);
        app.save_folder_editor(cx);
        let dialog = app.folders.editor.as_ref().expect("still open");
        assert!(
            dialog.load.error().is_none(),
            "the blank form was not even validated, let alone saved"
        );
    });
}

#[gpui_kit::test]
fn a_failed_load_cannot_save_and_retry_loads_again(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot_in = slot.clone();
    let handle = cx.open_window(size(px(1000.), px(700.)), move |window, cx| {
        let view = cx.new(|cx| {
            QuillApp::new_with_demo(window, cx, None, Some(ScreenshotDemo::named("ready-chats")))
        });
        *slot_in.borrow_mut() = Some(view.clone());
        let shell = cx.new(|_| QuillShell::new(view));
        Root::new(shell, window, cx)
    });
    let app = slot.borrow().clone().expect("app");
    let mut vcx = gpui_kit::VisualTestContext::from_window(handle.into(), cx);
    app.act_in(&mut vcx, |app, window, cx| {
        let dialog = FolderEditorDialog::new(
            window,
            cx,
            Some(5),
            FolderLoad::Failed("Couldn't load the folder.".into()),
        );
        app.folders.editor = Some(dialog);
        app.save_folder_editor(cx);
        let dialog = app.folders.editor.as_ref().expect("still open");
        assert!(
            dialog.load.error().is_none(),
            "nothing was validated or saved"
        );
        app.retry_folder_editor_load(cx);
        let dialog = app.folders.editor.as_ref().expect("still open");
        assert!(
            matches!(&dialog.load, FolderLoad::Failed(line) if !line.is_empty()),
            "Retry with no connection ends in the error again, not in a load that never ends"
        );
    });
}
