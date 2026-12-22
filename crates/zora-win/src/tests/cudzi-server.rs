//! Cudzí server SMB pre skúšku `app/tests/disk.ps1`. K ZORE nepatrí, zostavuje ho iba skúška.
//!
//! Keď sa Windows prihlasuje sám k sebe, zapamätané údaje obíde a vezme prihlásené konto. Tento
//! program sa preto tvári ako iný počítač: prijme prihlásenie, povie meno a či heslo sedí, a prístup
//! vždy odmietne. Správne heslo dostane na vstup; odtlačok, ktorý prišiel, nikdy nevypíše.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Iný než 445, ten patrí serveru Windows.
const PORT: u16 = 4450;
const CHALLENGE: [u8; 8] = *b"ZORA\x01\x02\x03\x04";
const MORE: u32 = 0xC000_0016;
const REFUSED: u32 = 0xC000_006D;
const NTLM: [u8; 12] = [6, 10, 0x2B, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 10];
const SPNEGO: [u8; 8] = [6, 6, 0x2B, 6, 1, 5, 5, 2];

/// Údaj vo formáte DER.
fn der(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let data = parts.concat();
    let mut out = vec![tag];
    match data.len() {
        n @ 0..128 => out.push(n as u8),
        n => out.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend(data);
    out
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at + 2)?;
    Some(usize::from(u16::from_le_bytes(bytes.try_into().ok()?)))
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Ponuka: iba SMB 2.1 a iba prihlásenie NTLM.
fn negotiate(dialect: u16) -> Vec<u8> {
    let list = der(0x30, &[&NTLM]);
    let offer = der(0xA0, &[&der(0x30, &[&der(0xA0, &[&list])])]);
    let token = der(0x60, &[&SPNEGO, &offer]);
    let mut body = Vec::new();
    for number in [65, 1, dialect, 0] {
        body.extend(number.to_le_bytes());
    }
    body.extend(*b"zora-cudzi-serve");
    for number in [0_u32, 65536, 65536, 65536, 0, 0, 0, 0] {
        body.extend(number.to_le_bytes());
    }
    body.extend(128_u16.to_le_bytes());
    body.extend((token.len() as u16).to_le_bytes());
    body.extend([0; 4]);
    body.extend(token);
    body
}

/// Výzva pre NTLM pod menom iného počítača.
fn challenge() -> Vec<u8> {
    let name = wide("CUDZI-SERVER");
    let mut info = Vec::new();
    for (kind, value) in [
        (2_u16, &name[..]),
        (1, &name),
        (4, &name),
        (3, &name),
        (0, &[]),
    ] {
        info.extend(kind.to_le_bytes());
        info.extend((value.len() as u16).to_le_bytes());
        info.extend(value);
    }
    let field = |length: usize, at: usize| {
        let length = (length as u16).to_le_bytes();
        [&length[..], &length, &(at as u32).to_le_bytes()].concat()
    };
    let mut token = b"NTLMSSP\0\x02\0\0\0".to_vec();
    token.extend(field(name.len(), 56));
    token.extend(0xE28A_8215_u32.to_le_bytes());
    token.extend(CHALLENGE);
    token.extend([0; 8]);
    token.extend(field(info.len(), 56 + name.len()));
    token.extend([10, 0, 0x65, 0x4A, 0, 0, 0, 15]);
    token.extend(name);
    token.extend(info);
    let state = der(0xA0, &[&der(10, &[&[1]])]);
    let answer = der(0xA2, &[&der(4, &[&token])]);
    let reply = der(
        0xA1,
        &[&der(0x30, &[&state, &der(0xA1, &[&NTLM]), &answer])],
    );
    let mut body = [9, 0, 0, 0, 72, 0].to_vec();
    body.extend((reply.len() as u16).to_le_bytes());
    body.extend(reply);
    body
}

/// Kto sa prihlasuje a či pozná heslo, podľa odpovede NTLMv2.
fn judge(token: &[u8], password: &str) -> Option<String> {
    let part = |at: usize| {
        let start = u16_at(token, at + 4)?;
        token.get(start..start + u16_at(token, at)?)
    };
    let text = |data: &[u8]| {
        let units = data
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]));
        String::from_utf16_lossy(&units.collect::<Vec<_>>())
    };
    let (answer, domain, user) = (part(20)?, text(part(28)?), text(part(36)?));
    if user.is_empty() || answer.len() <= 24 {
        return Some(format!(
            "prihlásenie bez mena, dĺžka odpovede {}",
            answer.len()
        ));
    }
    let key = hash(None, &wide(password));
    let key = hash(Some(&key), &wide(&(user.to_uppercase() + &domain)));
    let (proof, rest) = answer.split_at(16);
    let good = hash(Some(&key), &[&CHALLENGE, rest].concat()) == proof;
    let word = if good { "sedí" } else { "nesedí" };
    Some(format!("{user}, heslo {word}"))
}

/// MD4, s kľúčom HMAC-MD5. NTLM iné nepozná.
fn hash(key: Option<&[u8]>, data: &[u8]) -> [u8; 16] {
    #[link(name = "bcrypt", kind = "raw-dylib")]
    unsafe extern "system" {
        fn BCryptHash(
            kind: usize,
            key: *const u8,
            key_size: u32,
            data: *const u8,
            data_size: u32,
            out: *mut u8,
            out_size: u32,
        ) -> i32;
    }
    let mut out = [0; 16];
    let kind = if key.is_some() { 0x91 } else { 0x11 };
    let (key_size, size) = (key.map_or(0, <[u8]>::len) as u32, data.len() as u32);
    let (key, out_at) = (
        key.map_or(std::ptr::null(), <[u8]>::as_ptr),
        out.as_mut_ptr(),
    );
    // SAFETY: všetky dĺžky sú skutočné, bez kľúča je ukazovateľ nulový a údaje sa iba čítajú.
    let status = unsafe { BCryptHash(kind, key, key_size, data.as_ptr(), size, out_at, 16) };
    assert_eq!(status, 0, "odtlačok");
    out
}

fn serve(mut client: TcpStream, password: &str) -> io::Result<()> {
    client.set_read_timeout(Some(Duration::from_secs(30)))?;
    loop {
        let mut length = [0; 4];
        client.read_exact(&mut length)?;
        let mut message = vec![0; (u32::from_be_bytes(length) & 0xFF_FFFF) as usize];
        client.read_exact(&mut message)?;
        let ntlm = message.windows(8).position(|part| part == b"NTLMSSP\0");
        let token = ntlm.map_or(&[][..], |at| &message[at..]);
        let old = message.starts_with(b"\xFFSMB");
        let command = u16_at(&message, 12);
        eprintln!("prišiel príkaz {command:?}, krok NTLM {:?}", token.get(8));
        let (status, body) = match (command, token.get(8)) {
            _ if old => (0, negotiate(0x02FF)),
            (Some(0), _) => (0, negotiate(0x0210)),
            (Some(1), Some(1)) => (MORE, challenge()),
            (Some(1), Some(3)) => {
                println!(
                    "{}",
                    judge(token, password).unwrap_or("nečitateľné".to_owned())
                );
                (REFUSED, vec![9, 0, 0, 0, 0, 0, 0, 0, 0])
            }
            _ => (REFUSED, vec![9, 0, 0, 0, 0, 0, 0, 0, 0]),
        };
        let mut reply = vec![0; 64];
        if !old && message.len() >= 64 {
            reply.copy_from_slice(&message[..64]);
        }
        reply[..6].copy_from_slice(b"\xFESMB\x40\0");
        reply[8..12].copy_from_slice(&status.to_le_bytes());
        reply[14..16].copy_from_slice(&[1, 0]);
        reply[16..24].copy_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]);
        if status != 0 {
            reply[40] = 7; // číslo prihlásenia, nesmie byť nula
        }
        reply[48..].fill(0);
        reply.extend(body);
        client.write_all(&(reply.len() as u32).to_be_bytes())?;
        client.write_all(&reply)?;
    }
}

fn main() -> io::Result<()> {
    let mut password = String::new();
    io::stdin().read_line(&mut password)?;
    let password: Arc<str> = password.trim_end_matches(['\r', '\n']).into();
    let listeners = [
        TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))?,
        TcpListener::bind((Ipv6Addr::UNSPECIFIED, PORT))?,
    ];
    println!("čaká");
    let threads = listeners.map(|listener| {
        let password = password.clone();
        thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let password = password.clone();
                thread::spawn(move || serve(client, &password));
            }
        })
    });
    threads
        .into_iter()
        .for_each(|thread| thread.join().expect("vlákno"));
    Ok(())
}
