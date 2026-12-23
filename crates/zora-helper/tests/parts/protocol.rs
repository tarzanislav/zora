//! Reč medzi časťami: hranice, poškodené správy a náhodné bajty.

use std::io::{self, ErrorKind, Read, Write};
use std::time::Duration;

use zora_helper::Link;
use zora_helper::protocol::{MAX_REQUEST, Reply, Request, SetReport, SetResult, receive, send};

use crate::support::{EDGE, Random, choice};

const TIME: Duration = Duration::from_secs(1);
const UNDO: Request = Request::Undo {
    record: 1,
    close: false,
};

/// Spojenie, ktoré dá vopred pripravené bajty a pamätá si, koľko miesta si čítanie pýtalo.
#[derive(Default)]
struct Tape {
    input: Vec<u8>,
    position: usize,
    output: Vec<u8>,
    largest_read: usize,
}

impl Tape {
    fn new(input: Vec<u8>) -> Self {
        Self {
            input,
            ..Self::default()
        }
    }

    fn frame(text: &[u8]) -> Self {
        let length = u32::try_from(text.len()).unwrap();
        Self::new([&length.to_le_bytes(), text].concat())
    }
}

impl Read for Tape {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.largest_read = self.largest_read.max(buffer.len());
        // po kúskoch, ako to vie urobiť aj skutočný kanál
        let count = buffer.len().min(7).min(self.input.len() - self.position);
        buffer[..count].copy_from_slice(&self.input[self.position..][..count]);
        self.position += count;
        Ok(count)
    }
}

impl Write for Tape {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.output.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Link for Tape {
    fn limit(&mut self, _: Duration) {}
}

fn request(tape: &mut Tape) -> Result<Request, ErrorKind> {
    receive(tape, TIME, MAX_REQUEST).map_err(|error| error.kind())
}

#[test]
fn messages_survive_the_way_there_and_back() {
    for message in [
        Request::Set(vec![
            choice(EDGE, None),
            choice("žltý \"kôň\"", Some("PC-01")),
        ]),
        UNDO,
    ] {
        let mut tape = Tape::default();
        send(&mut tape, TIME, &message).unwrap();
        assert_eq!(request(&mut Tape::new(tape.output)), Ok(message));
    }
    let message = Reply::Set(SetResult {
        setting: EDGE.to_owned(),
        report: SetReport::Failed {
            reason: "dôvod".to_owned(),
            restored: true,
        },
        left_out: vec!["batéria".to_owned()],
    });
    let mut tape = Tape::default();
    send(&mut tape, TIME, &message).unwrap();
    let mut tape = Tape::new(tape.output);
    assert_eq!(
        receive::<Reply>(&mut tape, TIME, MAX_REQUEST).unwrap(),
        message
    );
}

#[test]
fn length_has_a_hard_limit_and_is_not_trusted() {
    let undo = br#"{"version":5,"message":{"undo":{"record":1,"close":false}}}"#;
    // Presne po strop áno, o bajt viac nie.
    let mut text = undo.to_vec();
    text.resize(MAX_REQUEST as usize, b' ');
    assert_eq!(request(&mut Tape::frame(&text)), Ok(UNDO));
    text.push(b' ');
    assert_eq!(
        request(&mut Tape::frame(&text)),
        Err(ErrorKind::InvalidData)
    );
    for length in [0, MAX_REQUEST + 1, u32::MAX] {
        let mut tape = Tape::new(length.to_le_bytes().to_vec());
        assert_eq!(request(&mut tape), Err(ErrorKind::InvalidData), "{length}");
        assert_eq!(tape.position, 4);
    }
    // Ohlásených 64 KB, prišlo 30 bajtov: miesto sa nesmie pripraviť podľa ohlásenej dĺžky.
    let mut input = MAX_REQUEST.to_le_bytes().to_vec();
    input.extend_from_slice(undo);
    let mut tape = Tape::new(input);
    assert_eq!(request(&mut tape), Err(ErrorKind::UnexpectedEof));
    assert!(tape.largest_read <= 1024, "{}", tape.largest_read);
}

#[test]
fn truncated_message_is_an_error_at_every_byte() {
    let mut tape = Tape::default();
    send(&mut tape, TIME, &UNDO).unwrap();
    for end in 0..tape.output.len() {
        let cut = tape.output[..end].to_vec();
        assert_eq!(
            request(&mut Tape::new(cut)),
            Err(ErrorKind::UnexpectedEof),
            "{end}"
        );
    }
}

#[test]
fn only_exact_messages_are_understood() {
    let nested = format!(
        r#"{{"version":5,"message":{}1{}}}"#,
        "[".repeat(20_000),
        "]".repeat(20_000)
    );
    for text in [
        r#"{"version":5,"message":"spusti"}"#,
        r#"{"version":5,"message":"quit"}"#,
        r#"{"version":5,"message":{"run":"cmd.exe"}}"#,
        r#"{"version":5,"message":{"set":"pocitac.edge-na-pozadi"}}"#,
        r#"{"version":5,"message":{"set":[1]}}"#,
        r#"{"version":5,"message":{"set":["a"]}}"#,
        r#"{"version":5,"message":{"set":[{"id":"a"}]}}"#,
        r#"{"version":5,"message":{"set":[{"id":"a","text":1}]}}"#,
        r#"{"version":5,"message":{"set":[{"id":"a","text":null,"value":"x"}]}}"#,
        r#"{"version":5,"message":{"set":[],"undo":null}}"#,
        r#"{"version":5,"message":{"undo":{"entries":[]}}}"#,
        r#"{"version":5,"message":"undo"}"#,
        r#"{"version":5,"message":{"undo":{}}}"#,
        r#"{"version":5,"message":{"undo":{"record":1}}}"#,
        r#"{"version":5,"message":{"undo":{"record":1,"close":1}}}"#,
        r#"{"version":5,"message":{"close":{"record":1}}}"#,
        r#"{"version":5,"message":{"undo":{"record":-1,"close":false}}}"#,
        r#"{"version":5,"message":{"undo":{"record":"1","close":false}}}"#,
        r#"{"version":5,"message":{"undo":{"record":1,"close":false,"entries":[]}}}"#,
        r#"{"version":5,"message":{"undo":{"record":1,"close":false}},"record":"C:\\x"}"#,
        r#"{"version":5,"version":5,"message":{"undo":{"record":1,"close":false}}}"#,
        r#"{"version":5,"message":{"undo":{"record":1,"close":false}}}{"version":5,"message":{"undo":{"record":1,"close":false}}}"#,
        r#"{"version":5}"#,
        r#"{"message":{"undo":{"record":1,"close":false}}}"#,
        r#"{"version":2,"message":{"undo":{"record":1,"close":false}}}"#,
        r#"{"version":0,"message":{"undo":{"record":1,"close":false}}}"#,
        r#"{"version":"1","message":{"undo":{"record":1,"close":false}}}"#,
        r#"{"version":-1,"message":{"undo":{"record":1,"close":false}}}"#,
        "null",
        "\u{feff}{}",
        &nested,
    ] {
        let result = request(&mut Tape::frame(text.as_bytes()));
        assert_eq!(result, Err(ErrorKind::InvalidData), "{text:.80}");
    }
    let invalid_utf8 = b"{\"version\":1,\"message\":{\"set\":[\"\xFF\"]}}";
    assert_eq!(
        request(&mut Tape::frame(invalid_utf8)),
        Err(ErrorKind::InvalidData)
    );
    let other = Tape::frame(br#"{"version":7,"message":{"nove":1}}"#);
    let error = receive::<Request>(&mut { other }, TIME, MAX_REQUEST).unwrap_err();
    assert!(error.to_string().contains("verzia správy 7"), "{error}");
}

#[test]
fn random_bytes_never_break_the_reader() {
    let mut random = Random(0x5A4F_5241);
    for _ in 0..100_000 {
        let length = random.below(64);
        let mut input: Vec<u8> = (0..length).map(|_| random.next() as u8).collect();
        // Polovica dostane pravdivú dĺžku, aby sa skúšal aj obsah.
        if random.below(2) == 0 && length >= 4 {
            input[..4].copy_from_slice(&(length as u32 - 4).to_le_bytes());
        }
        assert!(request(&mut Tape::new(input)).is_err());
    }
}
