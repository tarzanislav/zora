//! Spojenie v pamäti: skrytá časť môže bežať aj v tom istom programe, keď ten práva správcu už má.

use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::time::Duration;

use crate::Link;

/// Jeden koniec spojenia. Časový limit nepozná: keď druhá strana skončí, čítanie aj zápis zlyhajú.
#[derive(Debug)]
pub struct Wire {
    /// Čo poslala druhá strana.
    pub reader: PipeReader,
    /// Kam ide, čo sa posiela jej.
    pub writer: PipeWriter,
}

impl Wire {
    /// Oba konce nového spojenia.
    pub fn pair() -> io::Result<(Self, Self)> {
        let (reader, other_writer) = io::pipe()?;
        let (other_reader, writer) = io::pipe()?;
        let other = Self {
            reader: other_reader,
            writer: other_writer,
        };
        Ok((Self { reader, writer }, other))
    }
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.writer.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Link for Wire {
    fn limit(&mut self, _: Duration) {}
}
