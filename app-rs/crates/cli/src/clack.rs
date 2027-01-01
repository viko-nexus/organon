//! The progress lines `start` prints with @clack/prompts (`intro`, `spinner`, `outro`), without
//! the spinner's animation frames, which depend on timing.

use std::io::Write;

use crate::Env;

pub struct Clack<'a> {
    out: &'a mut dyn Write,
    color: bool,
}

impl<'a> Clack<'a> {
    /// picocolors' `isColorSupported`: `FORCE_COLOR`, a terminal that is not dumb, or `CI`;
    /// never with `NO_COLOR`.
    pub fn new(out: &'a mut dyn Write, env: &Env) -> Self {
        let set = |key: &str| env.get(key).is_some();
        let color = !set("NO_COLOR")
            && (set("FORCE_COLOR")
                || (env.stdout_tty && env.get("TERM") != Some("dumb"))
                || set("CI"));
        Self { out, color }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[39m")
        } else {
            text.to_owned()
        }
    }

    fn write(&mut self, text: &str) {
        let _ = self.out.write_all(text.as_bytes());
        let _ = self.out.flush();
    }

    pub fn intro(&mut self, title: &str) {
        let bar = self.paint("90", "┌");
        self.write(&format!("{bar}  {title}\n"));
    }

    pub fn spinner_start(&mut self) {
        let bar = self.paint("90", "│");
        self.write(&format!("\x1b[?25l{bar}\n"));
    }

    pub fn spinner_stop(&mut self, message: &str) {
        let done = self.paint("32", "◇");
        self.write(&format!("{done}  {message}\n\x1b[?25h"));
    }

    pub fn outro(&mut self, message: &str) {
        let (bar, end) = (self.paint("90", "│"), self.paint("90", "└"));
        self.write(&format!("{bar}\n{end}  {message}\n\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_what_clack_prints_without_a_terminal() {
        let mut out = Vec::new();
        let mut clack = Clack::new(&mut out, &Env::default());
        clack.intro("organon start (Org)");
        clack.spinner_start();
        clack.spinner_stop("Host service running on port 5 (pid 7)");
        clack.outro("Running in background.");
        // Captured from @clack/prompts 0.10.1 with stdout piped.
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "┌  organon start (Org)\n\x1b[?25l│\n◇  Host service running on port 5 (pid 7)\n\x1b[?25h│\n└  Running in background.\n\n"
        );
    }
}
