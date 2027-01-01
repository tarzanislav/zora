//! Prevzaté podpisové moduly proti vzorom, ktoré vyrobil niekto iný: OpenSSL, NIST ACVP a Wycheproof.
//! Súbory vzorov sú prevzaté bez zmeny, pôvod je v `docs/kniznice.md`.

use serde_json::Value;
use zora_sign::dvojpodpis::{
    self, Chyba, SKUSOBNE_KLUCE, SKUSOBNE_SEMENO, TEXT_B, TajneKluce, VerejneKluce,
};
use zora_sign::ec::{self, Krivka};
use zora_sign::hmac::Hmac;
use zora_sign::sha2::{Sha256, Sha384};
use zora_sign::{Odtlacok, rovnake, slhdsa};

fn json(content: &str) -> Value {
    serde_json::from_str(content).unwrap()
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name]
        .as_str()
        .unwrap_or_else(|| panic!("chýba {name}"))
}

fn hex(value: &Value, name: &str) -> Vec<u8> {
    let digits = text(value, name);
    assert!(digits.len().is_multiple_of(2) && digits.bytes().all(|b| b.is_ascii_hexdigit()));
    let byte = |index| u8::from_str_radix(&digits[index..index + 2], 16).unwrap();
    (0..digits.len()).step_by(2).map(byte).collect()
}

/// Moduly sa tu neupravujú ani omylom: odtlačky patria súborom v commite, ktorý je v `docs/kniznice.md`.
#[test]
fn taken_modules_are_unchanged() {
    for (content, expected) in [
        (
            &include_bytes!("../src/dvojpodpis.rs")[..],
            "bc6c0eea679e5667f1a3f920897a57a364bb83874affb184505790c7ada8ca67",
        ),
        (
            &include_bytes!("../src/ec.rs")[..],
            "b02ec149ea3586f2acdb24e2a62b228c02fa0fba22cba4d8ba38a3d054eaf11f",
        ),
        (
            &include_bytes!("../src/hmac.rs")[..],
            "b2237841350b326d8bd419f727f4f203c6b94b5297018f3cc78c683f6dd0a630",
        ),
        (
            &include_bytes!("../src/p384.rs")[..],
            "ad75e03e6436f591cee9d52f944f47a6528cf37856d29872bdbf6f21bda6baa4",
        ),
        (
            &include_bytes!("../src/sha2.rs")[..],
            "fd7dee957a3ea5ce9fe89bb8dedbcb2845608eef1d458a2129a79d5296bc4edd",
        ),
        (
            &include_bytes!("../src/slhdsa.rs")[..],
            "f1b12380d736b3655b7da16f6735a068350692869e5c8b6bca3fa75027ec8c62",
        ),
        (
            &include_bytes!("../src/velke.rs")[..],
            "3cc9f6e1f60dbda36070dd1f50657c187ee108646e992e705e487aa8a8f82bcc",
        ),
    ] {
        let digest = Sha256::z(content);
        let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(digest, expected);
    }
}

// ---- celý súbor podpisu ----

/// Uložený podpis jedného zo vzorov.
struct Sample {
    context: String,
    message: Vec<u8>,
    p384: String,
    slhdsa: String,
    signature: String,
}

impl Sample {
    fn read(content: &str) -> Self {
        let value = json(content);
        Self {
            context: text(&value, "kontext").to_owned(),
            message: hex(&value, "sprava_hex"),
            p384: text(&value, "p384").to_owned(),
            slhdsa: text(&value, "slhdsa").to_owned(),
            signature: text(&value, "podpis").to_owned(),
        }
    }

    fn keys(&self) -> VerejneKluce<'_> {
        VerejneKluce {
            p384: &self.p384,
            slhdsa: &self.slhdsa,
        }
    }

    /// Overí iný podpis tej istej správy tými istými kľúčmi.
    fn verify(&self, signature: &str) -> Result<(), Chyba> {
        dvojpodpis::over(&self.keys(), &self.context, &self.message, signature)
    }
}

/// Podpis od OpenSSL a podpis od ORCHIDEY verejným skúšobným kľúčom.
fn samples() -> [Sample; 2] {
    [
        Sample::read(include_str!("dvojpodpis/openssl.json")),
        Sample::read(include_str!("dvojpodpis/orchidea.json")),
    ]
}

const BOTH_WRONG: Result<(), Chyba> = Err(Chyba::Nesedi {
    p384: false,
    slhdsa: false,
});

#[test]
fn stored_signatures_are_valid() {
    for sample in samples() {
        assert_eq!(sample.verify(&sample.signature), Ok(()));
        assert_eq!(sample.signature.len(), TEXT_B);
    }
}

#[test]
fn everything_on_the_list_of_bad_signatures_is_refused() {
    let samples = samples();
    for (index, sample) in samples.iter().enumerate() {
        let good = &sample.signature;
        let (p384, slhdsa) = dvojpodpis::rozober(good).unwrap();

        // Zmenený bit v ktoromkoľvek z podpisov.
        for place in [0, 47, 48, 95] {
            let mut changed = p384;
            changed[place] ^= 1;
            let expected = Err(Chyba::Nesedi {
                p384: false,
                slhdsa: true,
            });
            let changed = dvojpodpis::do_textu(&changed, &slhdsa);
            assert_eq!(sample.verify(&changed), expected);
        }
        for place in (0..slhdsa.len()).step_by(97).chain([slhdsa::PODPIS_B - 1]) {
            let mut changed = slhdsa.clone();
            changed[place] ^= 1;
            let expected = Err(Chyba::Nesedi {
                p384: true,
                slhdsa: false,
            });
            let changed = dvojpodpis::do_textu(&p384, &changed);
            assert_eq!(sample.verify(&changed), expected);
        }

        // Jeden podpis z tohto vzoru a druhý z toho druhého, hoci podpisujú tú istú správu.
        let other = &samples[1 - index];
        assert_eq!(sample.message, other.message);
        let (other_p384, other_slhdsa) = dvojpodpis::rozober(&other.signature).unwrap();
        for mixed in [
            dvojpodpis::do_textu(&p384, &other_slhdsa),
            dvojpodpis::do_textu(&other_p384, &slhdsa),
        ] {
            assert!(matches!(sample.verify(&mixed), Err(Chyba::Nesedi { .. })));
        }

        // Iný kontext a správa dlhšia o bajt.
        let verify = |keys: &VerejneKluce<'_>, context: &str, message: &[u8]| {
            dvojpodpis::over(keys, context, message, good)
        };
        for context in ["ZORA vydanie v1", "ZORA programy v1"] {
            assert_eq!(verify(&sample.keys(), context, &sample.message), BOTH_WRONG);
        }
        let longer = [&sample.message[..], b"\n"].concat();
        assert_eq!(verify(&sample.keys(), &sample.context, &longer), BOTH_WRONG);

        // Skrátený a predĺžený podpis, CRLF.
        for length in [
            0,
            1,
            44,
            241,
            good.len() / 2,
            good.len() - 2,
            good.len() - 1,
        ] {
            let result = sample.verify(&good[..length]);
            assert!(matches!(result, Err(Chyba::Tvar(_))), "{length}");
        }
        for bad in [
            format!("{good}\n"),
            format!("{good}x"),
            format!("{good}{good}"),
            good.replace('\n', "\r\n"),
        ] {
            assert!(matches!(sample.verify(&bad), Err(Chyba::Tvar(_))));
        }

        // Prázdny kľúč, jeden aj oba.
        for keys in [
            VerejneKluce {
                p384: "",
                slhdsa: "",
            },
            VerejneKluce {
                p384: "",
                ..sample.keys()
            },
            VerejneKluce {
                slhdsa: "",
                ..sample.keys()
            },
        ] {
            let result = verify(&keys, &sample.context, &sample.message);
            assert_eq!(result, Err(Chyba::BezKlucov));
        }
    }
}

#[test]
fn public_test_key_gives_the_same_signature_again() {
    let [_, sample] = samples();
    assert_eq!(sample.keys(), SKUSOBNE_KLUCE);
    let signature = TajneKluce::z_nahody(&SKUSOBNE_SEMENO).podpis(
        &sample.context,
        &sample.message,
        &[0; slhdsa::NAHODA_B],
    );
    assert!(signature.unwrap() == sample.signature);
}

// ---- SLH-DSA-SHA2-128s: NIST ACVP ----

fn acvp(content: &str, mode: &str, count: usize) -> Vec<Value> {
    let value = json(content);
    assert_eq!(
        (text(&value, "mode"), text(&value, "parameterSet")),
        (mode, "SLH-DSA-SHA2-128s")
    );
    let tests = value["tests"].as_array().unwrap().clone();
    assert_eq!(tests.len(), count);
    tests
}

#[test]
fn nist_keys() {
    let content = include_str!("acvp/slh_dsa_sha2_128s_keyGen.json");
    for test in acvp(content, "keyGen", 10) {
        let seeds = ["skSeed", "skPrf", "pkSeed"].map(|name| hex(&test, name));
        let (secret, public) = slhdsa::kluce_zo_semien(&seeds.concat().try_into().unwrap());
        assert_eq!(secret.to_vec(), hex(&test, "sk"), "{}", test["tcId"]);
        assert_eq!(public.to_vec(), hex(&test, "pk"), "{}", test["tcId"]);
    }
}

#[test]
fn nist_signatures() {
    let content = include_str!("acvp/slh_dsa_sha2_128s_sigGen.json");
    let mut with_random = 0;
    for test in acvp(content, "sigGen", 6) {
        let random = test.get("additionalRandomness");
        let random: Option<[u8; slhdsa::NAHODA_B]> =
            random.map(|_| hex(&test, "additionalRandomness").try_into().unwrap());
        with_random += usize::from(random.is_some());
        let (context, message) = (hex(&test, "context"), hex(&test, "message"));
        let secret = hex(&test, "sk").try_into().unwrap();
        let signature = slhdsa::podpis(&secret, &context, &message, random.as_ref()).unwrap();
        assert!(signature == hex(&test, "signature"), "{}", test["tcId"]);
    }
    assert_eq!(with_random, 3);
}

#[test]
fn nist_verification() {
    let content = include_str!("acvp/slh_dsa_sha2_128s_sigVer.json");
    let mut valid = 0;
    for test in acvp(content, "sigVer", 9) {
        let expected = test["testPassed"].as_bool().unwrap();
        let [public, context, message, signature] =
            ["pk", "context", "message", "signature"].map(|name| hex(&test, name));
        let result = slhdsa::over(&public, &context, &message, &signature);
        assert_eq!(result, expected, "{}: {}", test["tcId"], test["reason"]);
        valid += usize::from(expected);
    }
    assert_eq!(valid, 2);
}

// ---- Wycheproof ----

/// Všetky vzory súboru aj so skupinou, do ktorej patria.
fn wycheproof(content: &str, algorithm: &str) -> Vec<(Value, Value)> {
    let value = json(content);
    assert_eq!(text(&value, "algorithm"), algorithm);
    let mut tests = Vec::new();
    for group in value["testGroups"].as_array().unwrap() {
        for test in group["tests"].as_array().unwrap() {
            tests.push((group.clone(), test.clone()));
        }
    }
    assert_eq!(Some(tests.len() as u64), value["numberOfTests"].as_u64());
    tests
}

/// Čísla r a s z podpisu v DER. Iba jediný správny zápis, ako ho predpisuje norma X.690.
fn from_der(der: &[u8]) -> Option<[Vec<u8>; 2]> {
    let body = |bytes: &[u8], tag: u8| -> Option<(Vec<u8>, Vec<u8>)> {
        let (&[found, length], rest) = bytes.split_first_chunk::<2>()?;
        // Obe čísla aj s hlavičkami majú najviac 102 bajtov, dlhší zápis dĺžky netreba.
        let whole = found == tag && length < 0x80 && rest.len() >= usize::from(length);
        whole.then(|| {
            let (body, rest) = rest.split_at(usize::from(length));
            (body.to_vec(), rest.to_vec())
        })
    };
    let number = |bytes: &[u8]| -> Option<(Vec<u8>, Vec<u8>)> {
        let (number, rest) = body(bytes, 2)?;
        let positive = number.first()? & 0x80 == 0;
        let shortest = number.len() == 1 || number[0] != 0 || number[1] & 0x80 != 0;
        (positive && shortest).then_some((number, rest))
    };
    let (numbers, after) = body(der, 0x30)?;
    let (r, rest) = number(&numbers)?;
    let (s, rest) = number(&rest)?;
    (after.is_empty() && rest.is_empty()).then_some([r, s])
}

/// Presne 48 bajtov, ako je v súbore podpisu; väčšie číslo sa do neho zapísať nedá.
fn fixed(number: &[u8]) -> Option<[u8; 48]> {
    let start = number.iter().position(|&b| b != 0).unwrap_or(number.len());
    let number = &number[start..];
    let mut fixed = [0; 48];
    fixed
        .len()
        .checked_sub(number.len())
        .map(|start| fixed[start..].copy_from_slice(number))?;
    Some(fixed)
}

#[test]
fn wycheproof_p384() {
    let content = include_str!("wycheproof/ecdsa_secp384r1_sha384_test.json");
    let (mut valid, mut reached) = (0, 0);
    for (group, test) in wycheproof(content, "ECDSA") {
        let key = hex(&group["publicKey"], "uncompressed");
        let message = Sha384::z(&hex(&test, "msg"));
        let numbers = from_der(&hex(&test, "sig"));
        let fixed = numbers.and_then(|[r, s]| Some((fixed(&r)?, fixed(&s)?)));
        let result = fixed.is_some_and(|(r, s)| {
            reached += 1;
            ec::over(Krivka::P384, &key, &message, &r, &s).is_ok()
        });
        let expected = match text(&test, "result") {
            "valid" => true,
            "invalid" => false,
            other => panic!("nerozhodnutý výsledok {other}"),
        };
        assert_eq!(result, expected, "{}: {}", test["tcId"], test["comment"]);
        valid += usize::from(expected);
    }
    // 75 zlých podpisov má správny zápis, takže ich musel odmietnuť samotný výpočet.
    assert_eq!((valid, reached), (194, 269));
}

fn wycheproof_hmac<H: Odtlacok>(content: &str, algorithm: &str) {
    for (group, test) in wycheproof(content, algorithm) {
        let length = group["tagSize"].as_u64().unwrap() as usize / 8;
        let tag = Hmac::<H>::z(&hex(&test, "key"), &hex(&test, "msg"));
        let result = rovnake(&tag[..length], &hex(&test, "tag"));
        assert_eq!(result, text(&test, "result") == "valid", "{}", test["tcId"]);
    }
}

#[test]
fn wycheproof_hmac_both() {
    wycheproof_hmac::<Sha256>(
        include_str!("wycheproof/hmac_sha256_test.json"),
        "HMACSHA256",
    );
    wycheproof_hmac::<Sha384>(
        include_str!("wycheproof/hmac_sha384_test.json"),
        "HMACSHA384",
    );
}
