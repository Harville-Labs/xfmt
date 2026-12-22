mod diagnostics;
mod document;
mod edits;
mod engine;
mod protocol;
mod server;
mod uri;

use std::{
    io::{self, BufReader, BufWriter, ErrorKind},
    process::ExitCode,
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    thread,
};

use lsp_server::Message;

use server::{Flow, Server};

/// What arrives from the client. A message can be unreadable without breaking those after it.
enum Incoming {
    Message(Message),
    Unreadable,
}

/// Serves an editor over stdin and stdout until it says goodbye or goes away.
pub(crate) fn serve() -> ExitCode {
    let (sender, receiver) = channel();
    thread::spawn(move || read(&sender));
    let mut server = Server::new(BufWriter::new(io::stdout().lock()));
    match answer(&mut server, &receiver) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("xfmt: the connection to the editor failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn read(sender: &Sender<Incoming>) {
    let mut input = BufReader::new(io::stdin());
    loop {
        let incoming = match Message::read(&mut input) {
            Ok(Some(message)) => Incoming::Message(message),
            Err(error) if error.kind() == ErrorKind::InvalidData => Incoming::Unreadable,
            Ok(None) | Err(_) => return,
        };
        if sender.send(incoming).is_err() {
            return;
        }
    }
}

/// Handles messages in order and looks for problems only when none is waiting, so a fast typist
/// never waits for the diagnostics of a text that is already gone.
fn answer(
    server: &mut Server<impl io::Write>,
    incoming: &Receiver<Incoming>,
) -> io::Result<ExitCode> {
    loop {
        let next = match incoming.try_recv() {
            Err(TryRecvError::Empty) if server.work_ahead()? => continue,
            Err(TryRecvError::Empty) => incoming.recv().ok(),
            Err(TryRecvError::Disconnected) => None,
            Ok(next) => Some(next),
        };
        let flow = match next {
            Some(Incoming::Message(message)) => server.handle(message)?,
            Some(Incoming::Unreadable) => server.lose_track()?,
            None => return Ok(ExitCode::FAILURE),
        };
        if let Flow::Exit(code) = flow {
            return Ok(code);
        }
    }
}
