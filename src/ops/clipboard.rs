use anyhow::{ensure, Context, Result};
use arboard::Clipboard;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    cell::RefCell,
    io::{self, IsTerminal, Write},
};

// On X11 the selection owner must stay alive to serve paste requests.
thread_local! {
    static CLIPBOARD: RefCell<Option<Clipboard>> = const { RefCell::new(None) };
}

fn native(text: &str) -> Result<()> {
    CLIPBOARD.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(Clipboard::new()?);
        }
        if let Some(clipboard) = slot {
            if let Err(err) = clipboard.set_text(text) {
                *slot = None;
                return Err(err.into());
            }
        }
        Ok(())
    })
}

pub fn copy(text: &str) -> Result<()> {
    ensure!(!text.contains('\0'), "Clipboard text contains a NUL byte");
    if let Err(err) = native(text) {
        let mut out = io::stdout().lock();
        ensure!(
            out.is_terminal(),
            "Clipboard unavailable ({err}) and output is redirected"
        );
        osc52(&mut out, text).with_context(|| format!("Clipboard unavailable ({err})"))?;
    }
    Ok(())
}

fn osc52(mut out: impl Write, text: &str) -> Result<()> {
    // Several terminals cap an OSC sequence at 100,000 bytes, including framing.
    ensure!(
        text.len() <= 74_991,
        "Text too long for OSC 52. Export to a file instead."
    );
    write!(out, "\x1b]52;c;{}\x07", STANDARD.encode(text))?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_uses_only_base64_for_arbitrary_text() {
        let mut buf = Vec::new();
        osc52(&mut buf, "中文\x07\x1b").unwrap();
        assert_eq!(buf, b"\x1b]52;c;5Lit5paHBxs=\x07");
        buf.clear();
        assert!(osc52(&mut buf, &"x".repeat(75_000)).is_err());
        assert!(buf.is_empty());
    }
}
