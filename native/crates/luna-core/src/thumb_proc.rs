//! Thumbnail helper process. Shell thumbnail handlers are third-party code; running them in a
//! child process (`luna.exe --thumb-helper`) means a crashing or hanging handler costs one
//! thumbnail, never the window. Protocol over the child's stdin/stdout:
//!
//! - request: `"{px}\t{t|i}\t{path}\n"`
//! - reply:   `"ok {width} {height}\n"` followed by `width * height * 4` bytes, or `"no\n"`.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::thumbs::{fetch, Image, Want};

/// The helper is restarted when one image takes longer than this (hung handler).
const TIMEOUT: Duration = Duration::from_secs(10);
/// Largest image the parent accepts (guards against a corrupt reply).
const MAX_SIDE: u32 = 2048;
/// `CREATE_NO_WINDOW`.
const NO_WINDOW: u32 = 0x0800_0000;

/// Command-line switch that turns `luna.exe` into the helper.
pub const HELPER_ARG: &str = "--thumb-helper";

fn encode(path: &str, px: u32, want: Want) -> String {
    let w = match want {
        Want::Thumb => 't',
        Want::Icon => 'i',
    };
    format!("{px}\t{w}\t{path}\n")
}

fn decode(line: &str) -> Option<(String, u32, Want)> {
    let mut parts = line.trim_end_matches(['\r', '\n']).splitn(3, '\t');
    let px = parts.next()?.parse().ok()?;
    let want = match parts.next()? {
        "t" => Want::Thumb,
        "i" => Want::Icon,
        _ => return None,
    };
    let path = parts.next()?.to_owned();
    (!path.is_empty()).then_some((path, px, want))
}

/// Reads one reply; `Ok(None)` is "no image", `Err` means the stream broke.
fn read_reply(out: &mut impl BufRead) -> std::io::Result<Option<Image>> {
    let mut header = String::new();
    if out.read_line(&mut header)? == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    let mut parts = header.split_whitespace();
    match parts.next() {
        Some("no") => Ok(None),
        Some("ok") => {
            let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
            let w: u32 = parts.next().and_then(|v| v.parse().ok()).ok_or_else(bad)?;
            let h: u32 = parts.next().and_then(|v| v.parse().ok()).ok_or_else(bad)?;
            if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
                return Err(bad());
            }
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            out.read_exact(&mut pixels)?;
            Ok(Some(Image {
                width: w,
                height: h,
                pixels,
            }))
        }
        _ => Err(std::io::ErrorKind::InvalidData.into()),
    }
}

fn write_reply(out: &mut impl Write, img: Option<&Image>) -> std::io::Result<()> {
    match img {
        Some(i) => {
            writeln!(out, "ok {} {}", i.width, i.height)?;
            out.write_all(&i.pixels)?;
        }
        None => out.write_all(b"no\n")?,
    }
    out.flush()
}

/// Child side: answers requests until stdin closes (the parent exited).
pub fn serve() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    // SAFETY: The helper's only thread owns its STA for the shell image factories.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for line in stdin.lock().lines() {
        let Ok(line) = line else { return };
        let img = decode(&line).and_then(|(path, px, want)| fetch(&path, px, want));
        if write_reply(&mut out, img.as_ref()).is_err() {
            return;
        }
    }
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<std::io::Result<Option<Image>>>,
}

/// Parent side: a lazily started helper, restarted after a crash or a hang.
pub struct Helper {
    exe: PathBuf,
    running: Option<Running>,
}

impl Helper {
    pub fn new(exe: PathBuf) -> Self {
        Self { exe, running: None }
    }

    fn start(&self) -> Option<Running> {
        use std::os::windows::process::CommandExt;
        let mut child = Command::new(&self.exe)
            .arg(HELPER_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, replies) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let reply = read_reply(&mut reader);
                let broken = reply.is_err();
                if tx.send(reply).is_err() || broken {
                    return;
                }
            }
        });
        Some(Running {
            child,
            stdin,
            replies,
        })
    }

    fn stop(&mut self) {
        if let Some(mut r) = self.running.take() {
            // The helper may already be gone; nothing else to clean up.
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }

    /// One image from the helper; `None` when it has none, crashed or hung.
    pub fn fetch(&mut self, path: &str, px: u32, want: Want) -> Option<Image> {
        // A helper that died since the last image (crash on an earlier file) shows up as a
        // broken pipe: restart it once and ask again. A hang is not retried; that file is
        // likely the cause.
        for _ in 0..2 {
            match self.try_fetch(path, px, want) {
                Attempt::Done(img) => return img,
                Attempt::Hung => return None,
                Attempt::Broken => {}
            }
        }
        None
    }

    fn try_fetch(&mut self, path: &str, px: u32, want: Want) -> Attempt {
        if self.running.is_none() {
            self.running = self.start();
        }
        let Some(r) = self.running.as_mut() else {
            return Attempt::Hung;
        };
        let sent = r
            .stdin
            .write_all(encode(path, px, want).as_bytes())
            .and_then(|()| r.stdin.flush());
        if sent.is_err() {
            self.stop();
            return Attempt::Broken;
        }
        match r.replies.recv_timeout(TIMEOUT) {
            Ok(Ok(img)) => Attempt::Done(img),
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                self.stop();
                Attempt::Broken
            }
            Err(RecvTimeoutError::Timeout) => {
                self.stop();
                Attempt::Hung
            }
        }
    }
}

enum Attempt {
    Done(Option<Image>),
    /// The helper is gone (crashed); worth one retry with a fresh one.
    Broken,
    /// No answer in time, or the helper can't start.
    Hung,
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip() {
        let line = encode(r"C:\a b\c.png", 96, Want::Thumb);
        assert_eq!(
            decode(&line),
            Some((r"C:\a b\c.png".into(), 96, Want::Thumb))
        );
        assert_eq!(decode("x\tt\tC:\\a"), None);
        assert_eq!(decode("16\tq\tC:\\a"), None);
        assert_eq!(decode("16\ti\t"), None);
    }

    #[test]
    fn replies_round_trip_and_reject_garbage() {
        let img = Image {
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        let mut buf = Vec::new();
        write_reply(&mut buf, Some(&img)).unwrap();
        write_reply(&mut buf, None).unwrap();
        let mut r = std::io::Cursor::new(buf);
        assert_eq!(read_reply(&mut r).unwrap(), Some(img));
        assert_eq!(read_reply(&mut r).unwrap(), None);
        assert!(read_reply(&mut r).is_err(), "end of stream");
        let mut huge = std::io::Cursor::new(b"ok 99999 1\n".to_vec());
        assert!(read_reply(&mut huge).is_err());
    }
}
