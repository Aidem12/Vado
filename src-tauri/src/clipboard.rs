//! What is copied on a computer goes with the cursor to the other one. Nothing looks at the clipboard meanwhile: only when
//! the cursor changes computer. See "Clipboard" in docs/protocol.md.
use crate::input::{Event, CLIP_MAX};
use crate::service::{log, MakeBoard};
use crate::wire::{fail, sha256, Result};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

/// A text, with the line ends of Linux, or an image as PNG.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub image: bool,
    pub data: Vec<u8>,
}

/// The clipboard of a system.
pub trait Board {
    /// None when there is nothing that can travel, or it is known that it is the same as the last time.
    fn get(&mut self) -> Option<Clip>;
    fn set(&mut self, clip: &Clip) -> std::result::Result<(), String>;
}

enum Job {
    /// Answers only when there is something new, and not larger than this.
    Get(usize, Sender<Clip>),
    Set(Clip),
    /// The last one that was given did not arrive.
    Lost,
}

/// Looks after the clipboard on a thread of its own: some programs take long to give what was copied.
pub struct Clipboard(Sender<Job>);

impl Clipboard {
    pub fn new(make: MakeBoard) -> Clipboard {
        let (jobs, all) = channel();
        thread::spawn(move || {
            let mut board = match make() {
                Ok(board) => board,
                Err(error) => return log(format_args!("the clipboard: {error}")),
            };
            // What both computers have.
            let mut last = None;
            for job in all {
                match job {
                    Job::Get(most, to) => {
                        let Some(clip) = board.get().filter(|clip| !clip.data.is_empty()) else { continue };
                        let mark = Some(sha256(&[&[clip.image as u8], &clip.data]));
                        if clip.data.len() > most.min(CLIP_MAX) {
                            log(format_args!("what was copied is too large: {} KB", clip.data.len() / 1024));
                        } else if mark != last {
                            last = mark;
                            let _ = to.send(clip);
                        }
                    }
                    Job::Set(clip) => match board.set(&clip) {
                        Ok(()) => last = Some(sha256(&[&[clip.image as u8], &clip.data])),
                        Err(error) => log(format_args!("the clipboard: {error}")),
                    },
                    Job::Lost => last = None,
                }
            }
        });
        Clipboard(jobs)
    }

    fn does(&self, job: Job) {
        let _ = self.0.send(job);
    }
}

/// The clipboards of a session: what goes out, a little each time so that the mouse never waits, and what comes in.
pub struct Exchange<'a> {
    board: &'a Clipboard,
    most: usize,
    /// The most that can be on its way: with more, the mouse and the pings would wait behind it in a slow network.
    window: usize,
    given: (Sender<Clip>, Receiver<Clip>),
    out: Option<Out>,
    coming: Option<(bool, usize, Vec<u8>)>,
    /// How much of what is coming the other one knows that arrived, and whether it has to know more.
    told: usize,
    tell: Option<u32>,
}

struct Out { data: Vec<u8>, sent: usize, got: usize }

impl<'a> Exchange<'a> {
    pub fn new(board: &'a Clipboard, most: usize, window: usize) -> Exchange<'a> {
        Exchange { board, most, window, given: channel(), out: None, coming: None, told: 0, tell: None }
    }

    /// Looks whether there is something to send.
    pub fn look(&self) {
        self.board.does(Job::Get(self.most, self.given.0.clone()));
    }

    /// Whether there is something that can go out now.
    pub fn busy(&self) -> bool {
        self.out.as_ref().is_some_and(|out| out.sent < out.data.len() && out.sent - out.got < self.window)
    }

    /// Adds the next piece of what has to go out, if it can, and what the other one has to know.
    pub fn send(&mut self, to: &mut Vec<u8>) {
        if let Some(size) = self.tell.take() {
            Event::Got(size).write(to);
        }
        while let Ok(clip) = self.given.1.try_recv() {
            Event::Clip { image: clip.image, size: clip.data.len() as u32 }.write(to);
            self.out = Some(Out { data: clip.data, sent: 0, got: 0 });
        }
        if !self.busy() {
            return;
        }
        let Some(out) = &mut self.out else { return };
        let end = (out.sent + self.window / 4).min(out.data.len());
        for piece in out.data[out.sent..end].chunks(4) {
            let mut four = [0; 4];
            four[..piece.len()].copy_from_slice(piece);
            Event::Piece(four).write(to);
        }
        out.sent = end;
    }

    /// For the log.
    pub fn about(&self) -> String {
        let out = self.out.as_ref().map(|out| format!(", sending the clipboard: {} of {} KB", out.got / 1024, out.data.len() / 1024));
        let coming = self.coming.as_ref().map(|coming| format!(", receiving the clipboard: {} of {} KB", coming.2.len() / 1024, coming.1 / 1024));
        [out, coming].into_iter().flatten().collect()
    }

    /// Something of the other clipboard. `wanted` is false when the person does not share it: then it is lost.
    pub fn take(&mut self, event: Event, wanted: bool) -> Result<()> {
        match event {
            Event::Clip { image, size } if size > 0 => (self.coming, self.told) = (Some((image, size as usize, vec![])), 0),
            // What was going out before can still be answered.
            Event::Got(size) => if let Some(out) = self.out.as_mut().filter(|out| (out.got..=out.sent).contains(&(size as usize))) {
                out.got = size as usize;
                if out.got == out.data.len() {
                    self.out = None;
                }
            },
            Event::Piece(four) => {
                let Some((_, size, data)) = &mut self.coming else { return fail("protocol") };
                data.extend_from_slice(&four[..(*size - data.len()).min(4)]);
                if data.len() == *size || data.len() - self.told >= self.window / 4 {
                    self.told = data.len();
                    self.tell = Some(self.told as u32);
                }
                if data.len() == *size {
                    let (image, _, data) = self.coming.take().unwrap();
                    if wanted {
                        self.board.does(Job::Set(Clip { image, data }));
                    }
                }
            }
            _ => return fail("protocol"),
        }
        Ok(())
    }
}

impl Drop for Exchange<'_> {
    fn drop(&mut self) {
        if self.out.is_some() || self.given.1.try_recv().is_ok() {
            self.board.does(Job::Lost);
        }
    }
}

const PIXELS: usize = 64 * 1024 * 1024;

/// The clipboard of this computer.
pub struct Own {
    board: arboard::Clipboard,
    /// How many times the clipboard of Windows had changed, the last time that it was looked at.
    #[cfg(windows)]
    seen: u32,
}

impl Own {
    pub fn open() -> std::result::Result<Box<dyn Board>, String> {
        Ok(Box::new(Own { board: arboard::Clipboard::new().map_err(|error| error.to_string())?, #[cfg(windows)] seen: 0 }))
    }
}

pub fn to_png(width: usize, height: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut data = vec![];
    let mut encoder = png::Encoder::new(&mut data, width.try_into().ok()?, height.try_into().ok()?);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(data)
}

/// Only what `to_png` makes, and not larger than what fits: it comes from another computer.
pub fn from_png(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(data)).read_info().ok()?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    if reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight) || width.checked_mul(height)? > PIXELS {
        return None;
    }
    let mut rgba = vec![0; width * height * 4];
    reader.next_frame(&mut rgba).ok()?;
    Some((width, height, rgba))
}

impl Board for Own {
    fn get(&mut self) -> Option<Clip> {
        #[cfg(windows)]
        {
            let now = crate::system::clipboard_changes();
            if now == self.seen || crate::system::clipboard_is_secret() {
                return None;
            }
            self.seen = now;
        }
        if let Ok(text) = self.board.get_text() {
            return Some(Clip { image: false, data: text.replace("\r\n", "\n").into_bytes() });
        }
        let image = self.board.get_image().ok().filter(|image| image.width * image.height <= PIXELS)?;
        Some(Clip { image: true, data: to_png(image.width, image.height, &image.bytes)? })
    }

    fn set(&mut self, clip: &Clip) -> std::result::Result<(), String> {
        let result = if clip.image {
            let (width, height, bytes) = from_png(&clip.data).ok_or("the image is not valid")?;
            self.board.set_image(arboard::ImageData { width, height, bytes: bytes.into() })
        } else {
            let text = std::str::from_utf8(&clip.data).map_err(|error| error.to_string())?;
            self.board.set_text(if cfg!(windows) { text.replace('\n', "\r\n") } else { text.into() })
        };
        #[cfg(windows)]
        {
            self.seen = crate::system::clipboard_changes();
        }
        result.map_err(|error| error.to_string())
    }
}
