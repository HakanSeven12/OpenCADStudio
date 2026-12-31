//! Whether the system clipboard still is as the drawing's own copy left it.
//! Something copied in another program since is what a paste is meant for.

use iced::Task;

use super::OpenCADStudio;
use crate::app::Message;

/// The system clipboard right after a copy of objects.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::app) enum OwnCopy {
    /// Not known: only a text the copy left there itself can tell.
    #[default]
    Unknown,
    /// The number the system counts the changes of its clipboard with.
    Count(u64),
    /// The text on it, hashed, where the system has no such number.
    Text(Option<u64>),
}

/// How often the system clipboard changed, where the system counts it.
fn count() -> Option<u64> {
    // Tests never look at the user's own clipboard.
    if crate::sys::TEST_ISOLATION {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        let count =
            // SAFETY: takes no arguments and only reads a counter of the
            // session; it opens nothing and has no preconditions.
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        // 0: no access to the clipboard of this session.
        return (count != 0).then_some(u64::from(count));
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSPasteboard;
        // SAFETY: called from the update loop, which runs on the main thread.
        let count = unsafe { NSPasteboard::generalPasteboard().changeCount() };
        return u64::try_from(count).ok();
    }
    #[allow(unreachable_code)]
    None
}

impl OwnCopy {
    pub(in crate::app) fn now() -> Self {
        count().map_or(Self::Unknown, Self::Count)
    }

    /// Whether something else may have been copied since. `written` is the
    /// text the copy itself put on the clipboard, hashed.
    pub(in crate::app) fn may_be_gone(self, written: Option<u64>) -> bool {
        match self {
            Self::Unknown => written.is_some(),
            Self::Count(then) => count() != Some(then),
            Self::Text(_) => true,
        }
    }

    /// Whether `text`, now on a clipboard that [`Self::may_be_gone`], came
    /// from elsewhere.
    pub(in crate::app) fn is_other(self, written: Option<u64>, text: u64) -> bool {
        match self {
            Self::Text(then) if then == Some(text) => false,
            _ => written != Some(text),
        }
    }
}

impl OpenCADStudio {
    /// Remembers the system clipboard as the copy just made left it.
    pub(in crate::app) fn mark_own_copy(&mut self) -> Task<Message> {
        self.copied.own_copy = OwnCopy::now();
        // The other systems tell their changes by the text alone. Without a
        // window nothing pastes from the system, and it cannot be read.
        #[cfg(target_os = "linux")]
        if self.copied.own_copy == OwnCopy::Unknown
            && !self.lifecycle.headless
            && !crate::sys::TEST_ISOLATION
        {
            return iced::clipboard::read_text().map(|text| {
                let text = text.ok().filter(|text| !text.is_empty());
                let hash = text.map(|text| Self::clipboard_text_hash(&text));
                Message::Clipboard(crate::ui::messages::ClipboardMsg::OwnCopyText(hash))
            });
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::OwnCopy;

    #[test]
    fn only_what_another_program_copied_since_takes_the_place_of_the_own_copy() {
        // The clipboard had the text 7 when objects were copied (#6031).
        let own = OwnCopy::Text(Some(7));
        assert!(own.may_be_gone(None));
        assert!(!own.is_other(None, 7) && own.is_other(None, 8));
        // The copy left a text of its own there.
        assert!(!OwnCopy::Text(None).is_other(Some(9), 9));
        assert!(OwnCopy::Text(None).is_other(Some(9), 7));
        // Not known what was there: its own copy, unless its own text went.
        assert!(!OwnCopy::Unknown.may_be_gone(None));
        assert!(OwnCopy::Unknown.may_be_gone(Some(9)));
        assert!(OwnCopy::Unknown.is_other(Some(9), 7) && !OwnCopy::Unknown.is_other(Some(9), 9));
    }
}
