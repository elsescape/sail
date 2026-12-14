//! The program behind a terminal, and what it has printed.

use std::{borrow::Cow, collections::HashMap, io, sync::Arc};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::Dimensions,
    sync::FairMutex,
    term::{Config, Osc52},
    tty,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::k8s::ShellCommand;

/// Passes on what happens in the thread that reads from the program.
#[derive(Clone)]
pub struct Events(UnboundedSender<Event>);

impl EventListener for Events {
    fn send_event(&self, event: Event) {
        // Fails once the terminal is closed, when it no longer matters.
        self.0.send(event).ok();
    }
}

/// A number of columns and lines.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

impl GridSize {
    fn window_size(self) -> WindowSize {
        let count = |count: usize| count.try_into().unwrap_or(u16::MAX);
        WindowSize {
            num_lines: count(self.lines),
            num_cols: count(self.columns),
            // Only matters to programs that draw images.
            cell_width: 1,
            cell_height: 1,
        }
    }
}

pub struct Process {
    term: Arc<FairMutex<Term<Events>>>,
    input: EventLoopSender,
    events: Option<UnboundedReceiver<Event>>,
    size: GridSize,
}

impl Process {
    pub fn start(command: ShellCommand) -> io::Result<Self> {
        let size = GridSize {
            columns: 80,
            lines: 24,
        };
        let options = tty::Options {
            shell: Some(tty::Shell::new(command.program, command.args)),
            working_directory: command.directory,
            // Otherwise the last thing a failing program says could be lost.
            drain_on_exit: true,
            env: HashMap::from_iter(
                command
                    .env
                    .into_iter()
                    .chain([("TERM".into(), "xterm-256color".into())]),
            ),
        };
        let pty = tty::new(&options, size.window_size(), 0)?;
        let config = Config {
            osc52: Osc52::Disabled,
            ..Default::default()
        };
        let (sender, events) = unbounded_channel();
        let sender = Events(sender);
        let term = Arc::new(FairMutex::new(Term::new(config, &size, sender.clone())));
        let event_loop = EventLoop::new(term.clone(), sender, pty, true, false)?;
        let input = event_loop.channel();
        event_loop.spawn();
        Ok(Self {
            term,
            input,
            events: Some(events),
            size,
        })
    }

    pub fn term(&self) -> &FairMutex<Term<Events>> {
        &self.term
    }

    /// What happens to the program. There is only one listener.
    pub fn take_events(&mut self) -> UnboundedReceiver<Event> {
        self.events.take().unwrap_or_else(|| unbounded_channel().1)
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.input.send(Msg::Input(bytes.into())).ok();
    }

    pub fn resize(&mut self, size: GridSize) {
        if self.size != size {
            self.size = size;
            self.input.send(Msg::Resize(size.window_size())).ok();
            self.term.lock().resize(size);
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // Hangs up on the program.
        self.input.send(Msg::Shutdown).ok();
    }
}
