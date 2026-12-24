// Added for Perfect SDR.

//! Pictures of the window's own content, without asking the desktop for the right to see the whole screen.

use std::sync::mpsc::{Receiver, Sender, channel};

use parking_lot::Mutex;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Four bytes for each pixel, opaque.
    pub rgba: Vec<u8>,
}

type Reply = Sender<Result<Picture, String>>;

static REQUEST: Mutex<Option<Reply>> = Mutex::new(None);

/// Asks for a picture of the next frame that is drawn. It never comes if the window is hidden and draws nothing.
pub fn capture_next_frame() -> Receiver<Result<Picture, String>> {
    let (reply, picture) = channel();
    *REQUEST.lock() = Some(reply);
    picture
}

pub(crate) fn requested() -> Option<Reply> {
    REQUEST.lock().take()
}
