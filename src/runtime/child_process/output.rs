use std::io::{self, Read, Write};
use std::thread::JoinHandle;

pub(super) enum Stream {
    Stdout,
    Stderr,
}

pub(super) fn read(mut pipe: impl Read, stream: Option<Stream>) -> io::Result<Vec<u8>> {
    #[cfg(unix)]
    let _signals = stream.as_ref().map(|_| super::foreground::BackgroundOutput::block()).transpose()?;
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut forwarding_error = None;
    loop {
        let size = match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(size) => size,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        output.extend_from_slice(&buffer[..size]);
        if forwarding_error.is_none() {
            let forwarded = match stream {
                Some(Stream::Stdout) => {
                    let mut stdout = io::stdout().lock();
                    stdout.write_all(&buffer[..size]).and_then(|_| stdout.flush())
                }
                Some(Stream::Stderr) => {
                    let mut stderr = io::stderr().lock();
                    stderr.write_all(&buffer[..size]).and_then(|_| stderr.flush())
                }
                None => Ok(()),
            };
            forwarding_error = forwarded.err();
        }
    }
    match forwarding_error {
        Some(error) => Err(error),
        None => Ok(output),
    }
}

pub(super) fn join(reader: JoinHandle<io::Result<Vec<u8>>>) -> io::Result<Vec<u8>> {
    reader.join().map_err(|_| io::Error::other("child output reader panicked"))?
}
