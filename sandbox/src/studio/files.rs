use super::*;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Prompt {
    #[default]
    Unsaved,
    OpenPath,
    SavePath,
    Overwrite,
}
#[derive(Clone, Default)]
pub(super) enum After {
    #[default]
    Stay,
    Empty,
    Load(PathBuf),
    Exit,
}
#[derive(Default)]
pub(super) struct Files {
    pub current: Option<PathBuf>,
    pub prompt: Prompt,
    pub after: After,
    overwrite_path: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseAction {
    Exit,
    Cancel,
    Defer,
}

impl Studio {
    pub(super) fn dispatch_close(
        &mut self,
        event_id: Option<u64>,
        handled: &mut Option<u64>,
        window: &mut WindowControl<'_>,
        prefs: &preferences::Preferences,
    ) {
        let pending = window
            .close_request()
            .map(|request| (request.id, request.deferred));
        if let Some((action, cancelled_drag)) = self.prepare_close(event_id, handled, pending) {
            prefs.save(self);
            if cancelled_drag {
                window.cancel_pointer_drag();
            }
            match action {
                CloseAction::Exit => {} // The runner exits after the callback.
                CloseAction::Cancel => window.cancel_close(),
                CloseAction::Defer => window.defer_close(),
            }
        }
    }

    fn prepare_close(
        &mut self,
        event_id: Option<u64>,
        handled: &mut Option<u64>,
        pending: Option<(u64, bool)>,
    ) -> Option<(CloseAction, bool)> {
        let (id, deferred) = pending?;
        if deferred || *handled == Some(id) || event_id.is_some_and(|event| event != id) {
            return None;
        }
        *handled = Some(id);
        self.placement = None;
        self.tools.close(&mut self.ui);
        let cancelled_drag = self.cancel_gesture();
        let action = if self.modal() {
            CloseAction::Cancel
        } else if self.scene.dirty() {
            self.files.after = After::Exit;
            self.prompt(Prompt::Unsaved);
            self.log("close");
            CloseAction::Defer
        } else {
            CloseAction::Exit
        };
        Some((action, cancelled_drag))
    }

    pub(super) fn prompt(&mut self, which: Prompt) {
        self.files.prompt = which;
        if which != Prompt::Overwrite {
            self.files.overwrite_path = None;
        }
        let path = matches!(which, Prompt::OpenPath | Prompt::SavePath);
        show(&mut self.ui, self.browser.panel, path);
        if path {
            self.cancel_gesture();
            self.browser.start();
            let initial = self.browser.initial_path(self.files.current.as_deref());
            if !self.path_field.reset(&initial.to_string_lossy()) {
                self.path_field.reset("");
            }
        }
        let label = match which {
            Prompt::Unsaved if self.scene.has_draft() => "Save changes including the object draft?",
            Prompt::Unsaved => "Unsaved changes. Save before continuing?",
            Prompt::OpenPath => "Open scene    /    Search by filename or title",
            Prompt::SavePath => "Save as    /    Choose a folder and enter a .scene path",
            Prompt::Overwrite => "Replace the existing scene file?",
        };
        if which == Prompt::Overwrite {
            self.ui.set_label(
                self.question,
                &format!(
                    "Replace {}?",
                    self.files
                        .overwrite_path
                        .as_deref()
                        .and_then(Path::file_name)
                        .unwrap_or_default()
                        .to_string_lossy()
                ),
            );
        } else {
            self.ui.set_label(self.question, label);
        }
        show(&mut self.ui, self.ids[&FilePath], path);
        show(&mut self.ui, self.ids[&Leave], which == Prompt::Unsaved);
        self.modal_change(true);
        if path {
            self.ui.set_focus(Some(self.ids[&FilePath]), true);
        }
    }
    pub(super) fn request(&mut self, after: After, window: &mut WindowControl<'_>) {
        self.files.after = after;
        if self.scene.dirty() {
            self.prompt(Prompt::Unsaved);
        } else if self.proceed() {
            window.request_exit();
        }
    }
    pub(super) fn cancel_file_action(&mut self) {
        self.files.after = After::Stay;
        self.files.overwrite_path = None;
        self.modal_change(false);
        self.scene.status = "Cancelled".into();
    }
    /// Complete the deferred file action. True requests exit from the runner.
    fn proceed(&mut self) -> bool {
        let action = std::mem::take(&mut self.files.after);
        self.files.overwrite_path = None;
        self.modal_change(false);
        let next = match action {
            After::Stay => return false,
            After::Exit => return true,
            After::Empty => None,
            After::Load(path) => Some(path),
        };
        let result = match &next {
            Some(path) => storage::load(&mut self.scene, path),
            None => self.scene.replace(scene::Document::empty()),
        };
        match result {
            Ok(()) => {
                if let Some(p) = &next {
                    self.browser.remember(p);
                }
                self.files.current = next;
                self.tab(0);
                self.page = 0;
                self.filter.reset("");
                self.row_selection = Default::default();
                self.field.reset(&self.scene.draft.name);
                self.frame_objects(true);
                self.scene.status = if self.files.current.is_some() {
                    "Scene loaded"
                } else {
                    "New scene"
                }
                .into();
                self.log("replaced");
            }
            Err(e) => self.scene.status = format!("Load failed: {e}"),
        }
        false
    }
    pub(super) fn save_as(&mut self, path: PathBuf) -> bool {
        match std::path::absolute(path) {
            Ok(path) => self.write_scene(path, false),
            Err(error) => {
                self.report_save_failure(&error.to_string());
                false
            }
        }
    }

    fn write_scene(&mut self, path: PathBuf, overwrite: bool) -> bool {
        match storage::save(&mut self.scene, &path, overwrite) {
            Ok(()) => {
                self.browser.remember(&path);
                self.files.current = Some(path);
                self.scene.status = "Scene saved".into();
                self.log("saved");
                self.proceed()
            }
            Err(storage::SaveError::DestinationExists) if !overwrite => {
                self.files.overwrite_path = Some(path);
                self.prompt(Prompt::Overwrite);
                self.log("overwrite-confirmation");
                false
            }
            Err(e) => {
                self.report_save_failure(&e.to_string());
                false
            }
        }
    }
    fn report_save_failure(&mut self, error: &str) {
        self.scene.status = format!("Save failed: {error}");
        self.ui.set_label(self.question, &self.scene.status);
        self.log("save-failed");
    }
    fn confirm_overwrite(&mut self) -> bool {
        if self.files.prompt == Prompt::Overwrite
            && let Some(path) = self.files.overwrite_path.clone()
        {
            return self.write_scene(path, true);
        }
        false
    }
    fn save_current(&mut self, window: &mut WindowControl<'_>) {
        if let Some(path) = self.files.current.clone() {
            if self.write_scene(path, true) {
                window.request_exit();
            }
        } else {
            self.prompt(Prompt::SavePath);
        }
    }
    pub(super) fn file_action(&mut self, id: Control, window: &mut WindowControl<'_>) {
        match id {
            New => self.request(After::Empty, window),
            Open => self.prompt(Prompt::OpenPath),
            SaveAs => self.prompt(Prompt::SavePath),
            Save => self.save_current(window),
            Keep => {
                window.cancel_close();
                self.cancel_file_action();
            }
            Leave => {
                if self.proceed() {
                    window.request_exit();
                }
            }
            Confirm => match self.files.prompt {
                Prompt::Unsaved => self.save_current(window),
                Prompt::OpenPath => {
                    self.request(After::Load(self.path_field.text().into()), window)
                }
                Prompt::SavePath => {
                    if self.save_as(PathBuf::from(self.path_field.text())) {
                        window.request_exit();
                    }
                }
                Prompt::Overwrite => {
                    if self.confirm_overwrite() {
                        window.request_exit();
                    }
                }
            },
            _ => unreachable!(),
        }
    }
    pub(super) fn file_input(&mut self, e: &InputEvent, window: &mut WindowControl<'_>) -> bool {
        if self.modal() {
            if self.browser_input(e, window) {
                return true;
            }
            if self.ui.focus() == Some(self.ids[&FilePath]) {
                if matches!(
                    e,
                    InputEvent::Key {
                        key: Key::Enter,
                        transition: KeyTransition::Pressed,
                        ..
                    }
                ) {
                    self.activate(Confirm, window);
                    return true;
                }
                match self.path_field.handle(e, window) {
                    Ok(handled) => return handled,
                    Err(e) => {
                        self.ui.set_label(self.question, &e.to_string());
                        return true;
                    }
                }
            }
            return false;
        }
        if !self.text_focus()
            && self.gesture.is_none()
            && self.scene.editing()
            && let InputEvent::Key {
                key,
                transition: KeyTransition::Pressed,
                modifiers,
                ..
            } = e
            && (modifiers.control || modifiers.super_key)
        {
            let action = match key {
                Key::N => New,
                Key::O => Open,
                Key::S if modifiers.shift => SaveAs,
                Key::S => Save,
                _ => return false,
            };
            self.activate(action, window);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_as_binds_consent_to_the_destination_and_defers_exit() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(format!("studio-overwrite-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let destination = root.join("competing.scene");
        let other = root.join("other.scene");
        let mut studio = Studio::new(false, false, 1.);
        studio.scene.draft.name = "Pending rename".into();
        let before = studio.scene.doc.clone();
        let draft = studio.scene.draft.clone();
        for path in [&destination, &other] {
            std::fs::write(path, b"keep these bytes").unwrap();
        }
        for confirm in [false, true] {
            studio.files.after = After::Exit;
            studio.prompt(Prompt::SavePath);
            assert!(!studio.save_as(destination.clone()));
            assert!(studio.files.prompt == Prompt::Overwrite);
            assert!(matches!(studio.files.after, After::Exit));
            assert!(studio.files.current.is_none());
            assert_eq!(studio.scene.doc, before);
            assert_eq!(studio.scene.draft, draft);
            assert_eq!(studio.scene.history(), 0);
            assert_eq!(std::fs::read(&destination).unwrap(), b"keep these bytes");
            // A text edit or stale input cannot redirect an open confirmation.
            studio.path_field.reset(other.to_str().unwrap());
            if confirm {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    let held = std::fs::OpenOptions::new()
                        .read(true)
                        .share_mode(1)
                        .open(&destination)
                        .unwrap();
                    assert!(!studio.confirm_overwrite());
                    assert!(studio.scene.status.contains("Save failed"));
                    assert!(matches!(studio.files.after, After::Exit));
                    assert!(studio.files.current.is_none());
                    assert_eq!(studio.scene.draft, draft);
                    assert_eq!(studio.scene.history(), 0);
                    assert_eq!(std::fs::read(&destination).unwrap(), b"keep these bytes");
                    drop(held);
                }
                assert!(studio.confirm_overwrite());
                assert!(!studio.confirm_overwrite());
                assert_eq!(studio.scene.history(), 1);
                assert!(!studio.scene.dirty());
                let mut loaded = Scene::new();
                storage::load(&mut loaded, &destination).unwrap();
                assert_eq!(loaded.doc, studio.scene.doc);
                assert_eq!(
                    studio.files.current.as_ref(),
                    Some(&std::path::absolute(&destination).unwrap())
                );
            } else {
                studio.cancel_file_action();
                assert!(!studio.confirm_overwrite());
                assert_eq!(studio.scene.draft, draft);
                assert!(studio.files.current.is_none());
            }
            assert!(matches!(studio.files.after, After::Stay));
            assert_eq!(std::fs::read(&other).unwrap(), b"keep these bytes");
        }
        std::fs::remove_file(destination).unwrap();
        std::fs::remove_file(other).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn deferred_exit_is_blocked_by_io_or_validation_failure_until_discard_or_save() {
        let mut studio = Studio::new(false, false, 1.);
        let before = studio.scene.doc.clone();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../target")
            .join(format!("studio-save-exit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("new.scene");
        studio.scene.draft.name.clear();
        studio.files.after = After::Exit;
        studio.prompt(Prompt::SavePath);
        assert!(!studio.save_as(destination.clone()));
        assert!(!destination.exists());
        assert!(studio.files.prompt == Prompt::SavePath);
        assert!(matches!(studio.files.after, After::Exit));
        assert!(studio.proceed()); // Explicit Discard.
        assert!(!studio.proceed());
        assert_eq!(studio.scene.doc, before);
        assert_eq!(studio.scene.history(), 0);

        studio.scene.draft.name = "Valid draft".into();
        studio.files.after = After::Exit;
        studio.prompt(Prompt::SavePath);
        assert!(!studio.save_as(dir.join("missing/test.scene")));
        assert!(studio.scene.status.contains("Save failed"));
        assert!(studio.files.current.is_none());
        assert_eq!(studio.scene.doc, before);
        assert_eq!(studio.scene.draft.name, "Valid draft");
        assert_eq!(studio.scene.history(), 0);
        assert!(matches!(studio.files.after, After::Exit));
        assert!(studio.save_as(destination.clone()));
        assert!(!studio.proceed());
        assert_eq!(studio.scene.history(), 1);
        assert!(destination.is_file());
        std::fs::remove_file(destination).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn dirty_close_with_or_without_notification_prompts_once() {
        for (later_events, notification) in [(0, Some(1)), (255, Some(1)), (256, None)] {
            let mut studio = Studio::new(false, false, 1.);
            let original = studio.scene.doc.clone();
            studio.scene.draft.name = "Keep this draft".into();
            let draft = studio.scene.draft.clone();
            let mut handled = None;
            let pending = Some((1, false));
            let action = notification
                .and_then(|id| studio.prepare_close(Some(id), &mut handled, pending))
                .or_else(|| studio.prepare_close(None, &mut handled, pending));
            assert_eq!(action, Some((CloseAction::Defer, false)), "{later_events}");
            assert!(studio.modal());
            assert!(matches!(studio.files.after, After::Exit));
            assert!(studio.prepare_close(None, &mut handled, pending).is_none());

            studio.prompt(Prompt::SavePath);
            // A repeated request in a later update must keep the Save As step.
            let mut handled = None;
            assert!(
                studio
                    .prepare_close(Some(1), &mut handled, Some((1, true)))
                    .is_none()
            );
            assert!(studio.files.prompt == Prompt::SavePath);
            studio.cancel_file_action();
            assert!(!studio.modal());
            assert!(studio.prepare_close(None, &mut handled, None).is_none());
            assert!(matches!(studio.files.after, After::Stay));
            assert_eq!(studio.scene.doc, original);
            assert_eq!(studio.scene.draft, draft);
            assert_eq!(studio.scene.history(), 0);
        }
    }

    #[test]
    fn close_respects_event_order_and_an_existing_modal() {
        let mut studio = Studio::new(false, false, 1.);
        let mut handled = None;
        assert!(
            studio
                .prepare_close(Some(1), &mut handled, Some((2, false)))
                .is_none()
        );
        assert_eq!(
            studio.prepare_close(Some(2), &mut handled, Some((2, false))),
            Some((CloseAction::Exit, false))
        );
        // A later edit cannot turn an already handled close into another prompt.
        studio.scene.draft.name = "Later input".into();
        assert!(
            studio
                .prepare_close(None, &mut handled, Some((2, false)))
                .is_none()
        );
        assert!(!studio.modal());

        studio.prompt(Prompt::OpenPath);
        assert_eq!(
            studio.prepare_close(None, &mut handled, Some((3, false))),
            Some((CloseAction::Cancel, false))
        );
        assert!(studio.files.prompt == Prompt::OpenPath);
        assert!(studio.modal());
    }
    #[test]
    fn cancel_save_path_keeps_dirty_scene_and_pending_name() {
        let mut a = Studio::new(false, false, 1.);
        a.size = [1200., 700.];
        a.arrange();
        a.scene.draft.name = "Keep this draft".into();
        let original = a.scene.doc.clone();
        let old = a.scene.state(0);
        a.files.after = After::Empty;
        a.prompt(Prompt::Unsaved);
        assert!(a.modal());
        a.prompt(Prompt::SavePath);
        assert_eq!(a.ui.focus(), Some(a.ids[&FilePath]));
        a.cancel_file_action();
        assert!(matches!(a.files.after, After::Stay));
        assert!(!a.modal());
        assert_eq!(a.scene.doc, original);
        assert_eq!(a.scene.state(0), old);
        assert!(a.scene.dirty());
        assert_eq!(a.scene.draft.name, "Keep this draft");
    }
}
