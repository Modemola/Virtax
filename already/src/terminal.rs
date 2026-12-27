//! The person's own terminal.

use std::io;

use tokio::sync::mpsc;
use virtax::Terminal;

/// The terminal with every key given as it is; as it was before, once dropped.
pub struct Raw(libc::termios);

impl Raw {
    pub fn new() -> io::Result<Self> {
        // SAFETY: a zeroed termios is a valid place for tcgetattr to write to.
        let mut was = unsafe { std::mem::zeroed() };
        // SAFETY: valid pointers, and results checked.
        unsafe {
            if libc::tcgetattr(0, &raw mut was) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = was;
            libc::cfmakeraw(&raw mut raw);
            if libc::tcsetattr(0, libc::TCSANOW, &raw const raw) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self(was))
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: the settings tcgetattr gave.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &raw const self.0) };
    }
}

pub fn size() -> Terminal {
    // SAFETY: a zeroed winsize is a valid place for the call to write to.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    let got = unsafe { libc::ioctl(0, libc::TIOCGWINSZ, &raw mut size) };
    if got != 0 || size.ws_col == 0 || size.ws_row == 0 {
        return Terminal::new(80, 24);
    }
    Terminal::new(size.ws_col.into(), size.ws_row.into())
}

/// What is typed, read on a thread of its own.
pub fn keys() -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel(64);
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 4096];
        loop {
            // SAFETY: the buffer is valid for its length.
            let got = unsafe { libc::read(0, buffer.as_mut_ptr().cast(), buffer.len()) };
            if got <= 0 || send.blocking_send(buffer[..got as usize].to_vec()).is_err() {
                return;
            }
        }
    });
    receive
}
