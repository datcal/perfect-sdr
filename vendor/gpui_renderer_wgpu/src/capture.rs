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

/// Takes the picture for the receiver it came with.
pub struct Trigger(Reply);

impl Trigger {
    /// Asks for a picture of the next frame that is drawn. Call it while the wanted window renders, because the
    /// next frame of any window is taken.
    pub fn capture_next_frame(self) {
        *REQUEST.lock() = Some(self.0);
    }
}

/// The picture never comes if the window is hidden and draws nothing.
pub fn picture() -> (Trigger, Receiver<Result<Picture, String>>) {
    let (reply, picture) = channel();
    (Trigger(reply), picture)
}

pub(crate) fn requested() -> Option<Reply> {
    REQUEST.lock().take()
}
