//! Celý beh Dohľadu na napodobnenom počítači.

use std::collections::BTreeMap;
use std::fs::{self, File};

use zora_core::comparison::Moment;
use zora_core::hidden::Hidden;
use zora_watch::compare::{Goal, Own};
use zora_watch::events::{Channel, Event};
use zora_watch::memory::Memory;
use zora_watch::output::Output;
use zora_watch::processes::Running;
use zora_watch::snapshot::{Area, Fact, Facts};
use zora_watch::text::Cleaner;
use zora_watch::{Load, Subject, Usage, Watch, World};

use crate::TestFolder;

const ZORA: u32 = 100;
const OWN: u32 = 101;

/// Počítač, ktorý má v každom kole pripravený iný stav.
#[derive(Default)]
struct Computer {
    now: u64,
    clock: u64,
    running: Vec<(u32, u32, &'static str)>,
    /// Procesy s právami správcu, ktoré Windows bežnému kontu neotvorí.
    locked: Vec<u32>,
    codes: BTreeMap<u32, u32>,
    held: Vec<u32>,
    programs: Facts,
    own: Vec<Own>,
    /// Záznamy, ktoré ZORA pridá neskôr.
    next: Vec<Own>,
    old: Vec<Event>,
    new: Vec<Event>,
    /// Udalosti, ktoré skúška pošle neskôr.
    waiting: Vec<Event>,
    silent: bool,
    broken: bool,
    /// Odber udalostí prestal fungovať.
    deaf: bool,
}

impl World for Computer {
    fn now(&self) -> Moment {
        Moment {
            time: 1_798_472_165_000 + self.clock + self.now,
            uptime: 600_000 + self.now,
        }
    }

    fn processes(&mut self) -> Result<Vec<Running>, String> {
        if self.broken {
            return Err("prístup odmietnutý".to_owned());
        }
        let running = self.running.iter().map(|(id, parent, name)| Running {
            id: *id,
            parent: *parent,
            name: (*name).to_owned(),
        });
        Ok(running.collect())
    }

    fn is_zora(&self, name: &str) -> bool {
        name == "Zora.exe"
    }

    fn open(&mut self, id: u32) -> Option<bool> {
        self.held.push(id);
        (!self.locked.contains(&id)).then_some(false)
    }

    fn close(&mut self, id: u32) -> Option<u32> {
        self.held.retain(|held| *held != id);
        self.codes.get(&id).copied()
    }

    fn usage(&mut self, _: u32) -> Option<Usage> {
        Some(Usage {
            cpu: self.now / 100,
            memory: 50 << 20,
            written: 0,
        })
    }

    fn responds(&mut self, _: u32) -> Option<bool> {
        Some(!self.silent)
    }

    fn load(&mut self) -> Option<Load> {
        Some(Load {
            total: 4 * self.now,
            idle: 3 * self.now,
            free_memory: 4 << 30,
        })
    }

    fn free_space(&mut self) -> Option<u64> {
        Some(100 << 30)
    }

    fn read(&mut self, area: Area) -> Result<Facts, String> {
        match area {
            Area::Programs => Ok(self.programs.clone()),
            Area::Tasks => Err("plánovač neodpovedá".to_owned()),
            _ => Ok(Facts::new()),
        }
    }

    fn own(&mut self) -> Vec<Own> {
        self.own.clone()
    }

    fn subscribe(&mut self, channel: &'static Channel) -> Result<(), String> {
        match channel.name {
            "System" => Ok(()),
            _ => Err("prístup odmietnutý".to_owned()),
        }
    }

    fn history(
        &mut self,
        _: &Channel,
        max: usize,
        wanted: &dyn Fn(&Event) -> bool,
    ) -> Result<Vec<Event>, String> {
        let old = self.old.iter().rev();
        let old = old.take_while(|event| wanted(event)).take(max);
        Ok(old.cloned().collect())
    }

    fn events(&mut self, _: &'static Channel, _: usize) -> Result<Vec<Event>, String> {
        if self.deaf {
            return Err("odber zanikol".to_owned());
        }
        Ok(std::mem::take(&mut self.new))
    }
}

fn event(record: u64, number: u32, level: u8, time: u64) -> Event {
    named_event("Service Control Manager", record, number, level, time, "")
}

fn named_event(source: &str, record: u64, number: u32, level: u8, time: u64, data: &str) -> Event {
    let second = time / 1000;
    let text = format!(
        "<System><Provider Name='{source}'/><EventID>{number}</EventID><Level>{level}</Level>\
         <TimeCreated SystemTime='2026-12-28T15:{:02}:{:02}Z'/><EventRecordID>{record}</EventRecordID></System>\
         <EventData><Data Name='param1'>{data}</Data></EventData>",
        second / 60,
        second % 60
    );
    Event::parse(&text).unwrap()
}

/// Prejde beh po kolách: `rounds` pripraví počítač pred každým z nich. Vráti celý súbor.
fn watch(test: &TestFolder, computer: Computer, rounds: &[fn(&mut Computer)]) -> String {
    let path = test.0.join("dohlad.txt");
    let out = Output::new(Some(File::create(&path).unwrap()), None);
    let shared = std::cell::RefCell::new(computer);
    let mut world = Shared(&shared);
    let subject = Subject {
        own: OWN,
        root: ZORA,
        data: test.0.clone(),
        catalog: &[],
        head: vec!["prvý riadok".to_owned()],
    };
    let text = Cleaner::new(Hidden::new([("eva".to_owned(), "<konto>")]));
    let mut watch = Watch::new(&mut world, out, text, subject);
    watch.begin();
    let mut alive = true;
    for round in rounds {
        assert!(alive, "Dohľad skončil skôr");
        shared.borrow_mut().now += 1000;
        round(&mut shared.borrow_mut());
        alive = watch.tick();
    }
    assert!(!alive, "Dohľad neskončil");
    watch.finish("žiadny proces ZORY už nebeží");
    watch.close();
    let held = shared.borrow().held.clone();
    assert!(
        !held.contains(&ZORA),
        "skončený proces ostal otvorený: {held:?}"
    );
    fs::read_to_string(path).unwrap()
}

/// Počítač, ktorý skúška mení počas behu.
struct Shared<'a>(&'a std::cell::RefCell<Computer>);

macro_rules! pass {
    ($($name:ident($($arg:ident: $kind:ty),*) $(-> $result:ty)?;)*) => {
        $(fn $name(&mut self, $($arg: $kind),*) $(-> $result)? {
            self.0.borrow_mut().$name($($arg),*)
        })*
    };
}

impl World for Shared<'_> {
    fn now(&self) -> Moment {
        self.0.borrow().now()
    }

    fn is_zora(&self, name: &str) -> bool {
        self.0.borrow().is_zora(name)
    }

    pass! {
        processes() -> Result<Vec<Running>, String>;
        open(id: u32) -> Option<bool>;
        close(id: u32) -> Option<u32>;
        usage(id: u32) -> Option<Usage>;
        responds(id: u32) -> Option<bool>;
        load() -> Option<Load>;
        free_space() -> Option<u64>;
        read(area: Area) -> Result<Facts, String>;
        own() -> Vec<Own>;
        subscribe(channel: &'static Channel) -> Result<(), String>;
        history(
            channel: &Channel,
            max: usize,
            wanted: &dyn Fn(&Event) -> bool
        ) -> Result<Vec<Event>, String>;
        events(channel: &'static Channel, max: usize) -> Result<Vec<Event>, String>;
    }
}

fn computer() -> Computer {
    Computer {
        running: vec![
            (4, 0, "System"),
            (50, 4, "explorer.exe"),
            (ZORA, 50, "Zora.exe"),
            (OWN, ZORA, "Zora.exe"),
        ],
        locked: vec![200],
        ..Computer::default()
    }
}

fn has(text: &str, part: &str) {
    assert!(text.contains(part), "chýba <{part}>:\n{text}");
}

fn program(name: &str) -> (String, Fact) {
    (
        format!(r"hklm\{name}"),
        Fact::new(format!("program {name}"), "1.0"),
    )
}

/// Skrytá časť spustí inštalátor; popri tom niekto iný niečo pridá a ZORA sa nakoniec zatvorí.
#[test]
fn whole_run_tells_who_did_what() {
    let test = TestFolder::new("cely");
    let text = watch(
        &test,
        computer(),
        &[
            |pc| pc.running.push((60, 50, "eva.exe")),
            |pc| pc.running.push((150, 4, "consent.exe")),
            |pc| {
                pc.running.retain(|(id, ..)| ![60, 150].contains(id));
                pc.codes = BTreeMap::from([(60, 0xc000_0005), (200, 0), (210, 3010), (ZORA, 1)]);
                pc.running.push((200, ZORA, "Zora.exe"));
            },
            |pc| {
                pc.running.extend([
                    (210, 200, "setup.exe"),
                    (211, 200, "msiexec.exe"),
                    (212, 4, "msiexec.exe"),
                ])
            },
            |pc| {
                pc.running
                    .retain(|(id, ..)| ![200, 210, 211, 212].contains(id));
                pc.programs.extend(["ziadany", "pribaleny"].map(program));
                pc.own.push(Own {
                    choice: "program.ziadany".to_owned(),
                    place: Some((Area::Programs, r"hklm\ziadany".to_owned())),
                    after: Goal::Present,
                    before: Goal::Gone,
                });
            },
            |pc| {
                pc.programs.extend([program("cudzi")]);
                pc.running.push((213, 4, "msiexec.exe"));
            },
            |pc| pc.silent = true,
            |pc| pc.silent = false,
            |pc| pc.silent = false,
            |pc| pc.running.retain(|(id, ..)| ![ZORA, OWN].contains(id)),
        ],
    );
    for part in [
        "prvý riadok\r\n",
        "Dohľad beží.",
        "beží 3 procesov",
        "číta sa: System",
        "nečíta sa: Application – prístup odmietnutý",
        "nedajú sa prečítať úlohy: plánovač neodpovedá",
        "proces   nový      <konto>.exe (číslo 60), spustil explorer.exe",
        "<konto>.exe (číslo 60), po 2,0 s, kód 0xc0000005",
        "consent.exe (číslo 150), spustil System – Windows sa pýta na povolenie",
        "consent.exe (číslo 150), po 1,0 s",
        "Zora.exe (číslo 200), spustil Zora.exe – skrytá časť ZORY",
        "setup.exe (číslo 210), spustil Zora.exe – spustila ho skrytá časť ZORY",
        "setup.exe (číslo 210), po 1,0 s, kód 3010",
        "msiexec.exe (číslo 211), spustil Zora.exe – spustila ho skrytá časť ZORY\r\n",
        "msiexec.exe (číslo 212), spustil System – Windows Installer\r\n",
        "msiexec.exe (číslo 213), spustil System – Windows Installer, skrytá časť ZORY pritom nebeží",
        "po skončení skrytej časti",
        "[ZORA program.ziadany] program ziadany: nie je → 1.0",
        "[inštalátor spustený ZOROU] program pribaleny: nie je → 1.0",
        "[mimo ZORY] program cudzi: nie je → 1.0",
        "okno ZORY neodpovedá",
        "okno ZORY znova odpovedá",
        "Zora.exe (číslo 100), bežal už pred Dohľadom, kód 1 – ZORA",
        "--- ZORA: 1 ---",
        "--- inštalátor spustený ZOROU: 1 ---",
        "--- mimo ZORY: 1 ---",
        "Dohľad sám: procesor",
        "Koniec Dohľadu.\r\n",
    ] {
        has(&text, part);
    }
    assert!(
        !text.contains("eva") && !text.contains(&format!("číslo {OWN}")),
        "{text}"
    );
}

/// Druhé spustenie povie, čo sa medzitým zmenilo, a udalosti číta od záložky.
#[test]
fn next_run_continues_where_the_last_one_ended() {
    let test = TestFolder::new("medzi");
    let end: &[fn(&mut Computer)] = &[|pc| pc.running.truncate(2)];
    let minute = 60_000;
    let old = vec![
        event(1, 7040, 4, 10 * minute),
        event(2, 7034, 2, 35 * minute),
    ];
    let first = watch(
        &test,
        Computer {
            old: old.clone(),
            ..computer()
        },
        end,
    );
    has(&first, "udalosti Windows za posledných 15 minút:");
    has(
        &first,
        "2026-12-28 15:35:00.000  medzi    CHYBA     System: Service Control Manager 7034",
    );
    assert!(
        !first.contains("7040") && !first.contains("minulý Dohľad"),
        "{first}"
    );

    let mut second = computer();
    second.programs.extend([program("medzicasom")]);
    second.old = [old, vec![event(3, 7045, 4, 36 * minute)]].concat();
    // Reštart: počítač beží kratšie než naposledy.
    second.clock = 3_600_000;
    let text = watch(&test, second, end);
    has(
        &text,
        "minulý Dohľad bol 2026-12-28 15:36:06.000; Windows sa odvtedy spustil",
    );
    has(&text, "[mimo ZORY] program medzicasom: nie je → 1.0");
    has(&text, "udalosti Windows od minulého Dohľadu:");
    has(&text, "7045: pribudla služba");
    assert!(!text.contains("7034"), "{text}");
}

#[test]
fn killed_watch_is_known_next_time_and_clock_jump_is_told() {
    let test = TestFolder::new("zabity");
    {
        let out = Output::new(None, None);
        let mut world = computer();
        let subject = Subject {
            own: OWN,
            root: ZORA,
            data: test.0.clone(),
            catalog: &[],
            head: Vec::new(),
        };
        let mut watch = Watch::new(&mut world, out, Cleaner::default(), subject);
        watch.begin();
    }
    let text = watch(
        &test,
        computer(),
        &[
            |pc| pc.clock += 90_000,
            |pc| pc.now += 30_000,
            |pc| pc.broken = true,
            |pc| pc.broken = false,
            |pc| pc.running.truncate(2),
        ],
    );
    has(&text, "a nemá koniec: ukončil ho Windows");
    has(&text, "hodiny počítača sa posunuli dopredu o 90 s");
    has(&text, "Dohľad 31 s nebežal");
    has(&text, "procesy sa nedajú čítať: prístup odmietnutý");
}

/// Program, ktorý dookola vzniká a zaniká, súbor nezaplní.
#[test]
fn flood_of_processes_is_counted() {
    let test = TestFolder::new("zaplava");
    let mut rounds: Vec<fn(&mut Computer)> = Vec::new();
    for _ in 0..20 {
        rounds.push(|pc| pc.running.push((500, 50, "rychly.exe")));
        rounds.push(|pc| pc.running.retain(|(id, ..)| *id != 500));
    }
    rounds.push(|pc| pc.running.truncate(2));
    let text = watch(&test, computer(), &rounds);
    assert_eq!(text.matches("rychly.exe (číslo 500), spustil").count(), 5);
    has(&text, "rychly.exe nový: ešte 15×, nezapísané");
}

/// Desať rôznych služieb, ktoré zlyhali naraz, sa nespojí do piatich; tá istá dookola áno.
#[test]
fn different_errors_with_the_same_number_are_all_written() {
    let test = TestFolder::new("chyby");
    let failed = |record, name: &str| {
        named_event(
            "Service Control Manager",
            record,
            7000,
            2,
            37 * 60_000,
            name,
        )
    };
    let mut start = computer();
    let different = (0..10).map(|n| failed(n + 1, &format!("prva{n}")));
    start.waiting = different
        .chain((0..10).map(|n| failed(n + 11, "stala")))
        .collect();
    let text = watch(
        &test,
        start,
        &[
            |pc| pc.new = std::mem::take(&mut pc.waiting),
            |pc| pc.running.truncate(2),
        ],
    );
    assert_eq!(text.matches("služba: prva").count(), 10, "{text}");
    has(&text, "služba: stala: ešte 5×, nezapísané");
}

/// Záznam vzniká pred zmenou a zaniká až po jej vrátení. Snímka, ktorá padne medzi to, nikoho neobviní.
#[test]
fn snapshot_in_the_middle_of_a_change_is_put_right() {
    let test = TestFolder::new("medzitym");
    let record = |name: &str| Own {
        choice: format!("program.{name}"),
        place: Some((Area::Programs, format!(r"hklm\{name}"))),
        after: Goal::Present,
        before: Goal::Gone,
    };
    let mut start = computer();
    start.programs.extend([program("vrateny")]);
    start.own = vec![record("vrateny")];
    start.next = vec![record("neskory"), record("nikdy")];
    let helper: fn(&mut Computer) = |pc| pc.running.push((200, ZORA, "Zora.exe"));
    let text = watch(
        &test,
        start,
        &[
            helper,
            |pc| {
                pc.running.retain(|(id, ..)| *id != 200);
                pc.programs.remove(r"hklm\vrateny");
                pc.own.append(&mut pc.next);
            },
            helper,
            |pc| {
                pc.running.retain(|(id, ..)| *id != 200);
                pc.own.remove(0);
                pc.programs.extend([program("neskory")]);
            },
            |pc| pc.running.truncate(2),
        ],
    );
    has(&text, "[mimo ZORY] program vrateny: 1.0 → nie je");
    has(
        &text,
        "[ZORA vrátila program.vrateny] program vrateny: pôvod",
    );
    has(
        &text,
        "    [ZORA vrátila program.vrateny] program vrateny: 1.0 → nie je",
    );
    has(&text, "--- mimo ZORY: 0 ---");
    has(
        &text,
        "[ZORA program.neskory] program neskory: nie je → 1.0",
    );
    assert!(!text.contains("nevidel] program.neskory"), "{text}");
    assert_eq!(text.matches("nevidel] program.nikdy").count(), 1, "{text}");
}

/// Keď sa denník prestane dať čítať, Dohľad to povie raz a sleduje ďalej.
#[test]
fn lost_log_is_told_once() {
    let test = TestFolder::new("hluchy");
    let text = watch(
        &test,
        computer(),
        &[|pc| pc.deaf = true, |_| {}, |pc| pc.running.truncate(2)],
    );
    let lost = "CHYBA     denník System sa nedá čítať: odber zanikol";
    assert_eq!(text.matches(lost).count(), 1, "{text}");
    has(&text, "Koniec Dohľadu.");
}

/// Pri reštarte Windows Dohľad ukončí. Porovnanie aj pamäť už vtedy musia byť zapísané.
#[test]
fn comparison_is_written_as_soon_as_windows_starts_to_shut_down() {
    let change: fn(&mut Computer) = |pc| {
        pc.programs.extend([program("cudzi")]);
        pc.running.push((200, ZORA, "Zora.exe"));
    };
    let done: fn(&mut Computer) = |pc| pc.running.retain(|(id, ..)| *id != 200);
    let shutdown: fn(&mut Computer) = |pc| {
        let time = 37 * 60_000;
        pc.new = vec![
            named_event("User32", 7, 1074, 4, time, r"C:\x\Zora.exe (PC-7)"),
            named_event("Microsoft-Windows-Kernel-Power", 8, 109, 4, time, ""),
        ];
    };
    let title = "===== Čo sa zmenilo od začiatku po poslednú snímku =====";

    // Windows Dohľad ukončil hneď po oznámení.
    let test = TestFolder::new("restart");
    let path = test.0.join("a");
    let out = Output::new(Some(File::create(&path).unwrap()), None);
    let shared = std::cell::RefCell::new(computer());
    let mut world = Shared(&shared);
    let subject = Subject {
        own: OWN,
        root: ZORA,
        data: test.0.clone(),
        catalog: &[],
        head: Vec::new(),
    };
    let mut killed = Watch::new(&mut world, out, Cleaner::default(), subject);
    killed.begin();
    for round in [change, done, shutdown] {
        shared.borrow_mut().now += 1000;
        round(&mut shared.borrow_mut());
        assert!(killed.tick());
    }
    drop(killed);
    let text = fs::read_to_string(&path).unwrap();
    has(&text, "    [mimo ZORY] program cudzi: nie je → 1.0");
    has(&text, "Windows sa ide vypnúť alebo reštartovať.");
    assert_eq!(text.matches(title).count(), 1, "{text}");
    assert!(!text.contains("Koniec Dohľadu"));
    let memory = Memory::read(&test.0).unwrap().unwrap();
    assert!(!memory.finished && memory.records["System"] == 8);
    let programs = memory.snapshot.area(Area::Programs).unwrap();
    assert!(programs.contains_key(r"hklm\cudzi"));

    // Vypnutie sa zrušilo: sleduje sa ďalej a na konci je porovnanie ako vždy.
    let test = TestFolder::new("zrusene");
    let end: fn(&mut Computer) = |pc| pc.running.truncate(2);
    let text = watch(&test, computer(), &[change, done, shutdown, end]);
    has(&text, title);
    has(&text, "===== Čo sa zmenilo od začiatku po koniec =====");
}
