//! Tvar údajov v katalógu. Polia sú povinné (okrem `ac` a `dc` pri napájaní a `excludes`) a neznáme
//! pole je chyba, aby sa preklep v katalógu nikdy nestratil potichu.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::browsers::Browser;
use crate::drive::Drive;
use crate::names::Named;
use crate::startup::Item;

/// Jeden súbor katalógu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogFile {
    /// Verzia formátu, pozri [`super::FORMAT`].
    pub format: u32,
    /// Skupiny v poradí, v akom sa ukážu. Nastavenie sa smie hlásiť aj do skupiny z iného súboru.
    pub groups: Vec<Group>,
    /// Nastavenia v poradí, v akom sa ukážu.
    pub settings: Vec<Setting>,
}

/// Celý overený katalóg.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    /// Skupiny v poradí, v akom sa ukážu.
    pub groups: Vec<Group>,
    /// Nastavenia v poradí, v akom sa ukážu.
    pub settings: Vec<Setting>,
}

/// Skupina, v ktorej sa nastavenia ukážu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// Označenie, na ktoré sa odvolávajú nastavenia.
    pub id: String,
    /// Názov skupiny.
    pub name: String,
}

/// Jedno nastavenie, ktoré si môže používateľ vybrať.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    /// Trvalé jedinečné označenie, napríklad `pocitac.casove-pasmo`. Ukladá sa do profilov
    /// a záznamov, preto sa po vydaní už nemení.
    pub id: String,
    /// Označenie skupiny, v ktorej sa ukáže.
    pub group: String,
    /// Či je po spustení programu zaškrtnuté.
    pub recommended: bool,
    /// Krátky názov pri zaškrtávacom políčku.
    pub name: String,
    /// Čo nastavenie robí a prečo je užitočné.
    pub description: String,
    /// Vedľajší účinok. Ak žiadny nie je, treba to výslovne napísať.
    pub side_effect: String,
    /// Čo treba urobiť, aby sa zmena prejavila.
    pub restart: Restart,
    /// Koho sa nastavenie týka.
    pub scope: Scope,
    /// Edície Windows, na ktorých nastavenie funguje.
    pub editions: Vec<Edition>,
    /// Najnižšia zostava Windows (napríklad 22631).
    pub min_build: u32,
    /// Stránky výrobcu, z ktorých údaje pochádzajú. Aspoň jedna.
    pub sources: Vec<String>,
    /// Či výrobca toto nastavenie opisuje. Nezdokumentované ZORA používateľovi označí.
    pub documented: bool,
    /// Či sa dá pôvodný stav obnoviť.
    pub reversible: bool,
    /// Či nastavenie oslabuje bezpečnosť počítača.
    pub weakens_security: bool,
    /// Označenia volieb, ktoré s touto nemôžu platiť naraz. Stačí ich uviesť pri jednej z nich.
    #[serde(default)]
    pub excludes: Vec<String>,
    /// Čo sa má zmeniť. Spravidla jedna operácia, politiky ich mávajú viac.
    pub operations: Vec<Operation>,
}

/// Čo treba urobiť, aby sa zmena prejavila.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Restart {
    /// Nič, zmena platí hneď.
    None,
    /// Znova spustiť Prieskumníka.
    Explorer,
    /// Odhlásiť a prihlásiť konto.
    SignOut,
    /// Nič, týka sa to až ďalšieho prihlásenia.
    NextSignIn,
    /// Reštartovať počítač.
    Computer,
}

/// Koho sa nastavenie týka.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    /// Celý počítač; mení ho iba skrytá časť s právami správcu.
    Computer,
    /// Prihlásené konto; mení ho iba časť bez práv správcu.
    Account,
}

/// Edícia Windows 11.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Edition {
    /// Home.
    Home,
    /// Pro.
    Pro,
    /// Pro Education.
    ProEducation,
    /// Education.
    Education,
    /// Enterprise.
    Enterprise,
}

impl Edition {
    /// Všetky edície.
    pub(crate) const ALL: [Self; 5] = [
        Self::Home,
        Self::Pro,
        Self::ProEducation,
        Self::Education,
        Self::Enterprise,
    ];
}

impl fmt::Display for Edition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Home => "Home",
            Self::Pro => "Pro",
            Self::ProEducation => "Pro Education",
            Self::Education => "Education",
            Self::Enterprise => "Enterprise",
        })
    }
}

/// Pevná sada operácií. Nič iné ZORA nevie, a teda ani nemôže vykonať.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    /// Hodnota v registri.
    Registry(RegistryOperation),
    /// Politika – hodnota registra v časti vyhradenej pre politiky.
    Policy(RegistryOperation),
    /// Spúšťanie služby a jej zastavenie.
    Service(ServiceOperation),
    /// Nastavenie napájania.
    Power(PowerOperation),
    /// Časové pásmo.
    TimeZone(TimeZoneOperation),
    /// Vizuálny efekt prihláseného konta.
    SystemParameter(SystemParameterOperation),
    /// Správanie Prieskumníka pre prihlásené konto.
    Explorer(ExplorerOperation),
    /// Zvuky udalostí Windows a programov pre prihlásené konto.
    SoundScheme(SoundScheme),
    /// Či päť stlačení Shift zapne Lepkavé klávesy. Kto ich používa, tomu sa nemení nič.
    StickyKeysShortcut(bool),
    /// Názov, ktorý napíše človek.
    Text(TextOperation),
    /// Text z poľa tej istej voľby v ďalšom prehliadači.
    Browser(BrowserOperation),
    /// Prihlásenie k serveru údajmi od človeka a ich zapamätanie.
    NetworkLogin(NetworkLoginOperation),
    /// Pripojenie sieťového adresára ako disku.
    NetworkDrive(NetworkDriveOperation),
    /// Aplikácia zo Store nesmie bežať na pozadí, voľba „Nikdy“ v Nastaveniach.
    BackgroundApp(BackgroundOperation),
    /// Vypnutie programu po štarte. V katalógu byť nemôže, pozri [`crate::startup`].
    #[serde(skip)]
    Startup(StartupOperation),
    /// Úkon, ktorý má v programe vlastný kód.
    Special(SpecialOperation),
}

/// Zápis jednej hodnoty registra.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryOperation {
    /// Čo hodnota riadi, slovami pre človeka, napríklad „Pomoc na diaľku“.
    pub label: String,
    /// Koreň registra. Musí zodpovedať poľu `scope` nastavenia.
    pub hive: Hive,
    /// Kľúč bez koreňa, oddelený jednou opačnou lomkou.
    pub key: String,
    /// Názov hodnoty.
    pub value: String,
    /// Údaj, ktorý sa zapíše.
    pub data: RegistryData,
    /// Čo znamená, keď hodnota neexistuje, napríklad „rozhoduje Windows“.
    pub unset: String,
    /// Čo znamenajú známe údaje. Musí tu byť aj ten, ktorý sa zapíše; iný sa ukáže tak, ako je.
    pub states: Vec<RegistryWord>,
}

/// Význam jedného údaja v registri.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryWord {
    /// Údaj.
    pub data: RegistryData,
    /// Čo znamená, napríklad „zakázaná“.
    pub text: String,
}

/// Koreň registra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hive {
    /// `HKEY_LOCAL_MACHINE`, celý počítač.
    #[serde(rename = "HKLM")]
    LocalMachine,
    /// `HKEY_CURRENT_USER`, prihlásené konto.
    #[serde(rename = "HKCU")]
    CurrentUser,
}

/// Údaj v registri spolu s typom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegistryData {
    /// `REG_DWORD`.
    Dword(u32),
    /// `REG_QWORD`.
    Qword(u64),
    /// `REG_SZ`.
    String(String),
    /// `REG_EXPAND_SZ`.
    ExpandString(String),
}

/// Zmena služby.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceOperation {
    /// Názov pre človeka, napríklad „Vzdialený register“.
    pub label: String,
    /// Názov služby (nie zobrazovaný názov).
    pub name: String,
    /// Nový spôsob spúšťania.
    pub start: ServiceStart,
    /// Či spustenú službu aj zastaviť. Dá sa iba spolu so zakázaním, inak by sa mohla sama spustiť.
    pub stop: bool,
}

/// Spôsob spúšťania služby.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceStart {
    /// Automaticky.
    Automatic,
    /// Automaticky, oneskorene.
    AutomaticDelayed,
    /// Ručne.
    Manual,
    /// Zakázaná.
    Disabled,
}

/// Zmena napájania vo všetkých plánoch. Aspoň jedna z hodnôt `ac` a `dc` musí byť určená.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerOperation {
    /// GUID skupiny nastavení.
    pub subgroup: String,
    /// GUID nastavenia.
    pub setting: String,
    /// Hodnota pri napájaní zo siete; bez nej sa nemení.
    pub ac: Option<u32>,
    /// Hodnota pri napájaní z batérie; bez nej sa nemení.
    pub dc: Option<u32>,
}

/// Nastavenie časového pásma.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeZoneOperation {
    /// Označenie pásma vo Windows, napríklad `Central Europe Standard Time`.
    pub id: String,
}

/// Zapnutie alebo vypnutie jedného vizuálneho efektu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemParameterOperation {
    /// Ktorý efekt.
    pub effect: VisualEffect,
    /// Či má byť zapnutý.
    pub enabled: bool,
}

/// Vizuálne efekty, ktoré Microsoft opisuje pri `SystemParametersInfo`. Čísla konštánt sem
/// nepatria, pozná ich iba `zora-win`; katalóg si tak nemôže vypýtať iný parameter systému.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VisualEffect {
    /// Pohyb okna pri minimalizácii a obnovení.
    WindowAnimation,
    /// Pohyb prvkov vnútri okien.
    ClientAreaAnimation,
    /// Pohyb ponúk.
    MenuAnimation,
    /// Prelínanie ponúk.
    MenuFade,
    /// Pohyb rozbaľovacích polí.
    ComboBoxAnimation,
    /// Plynulé posúvanie zoznamov.
    ListBoxSmoothScrolling,
    /// Miznutie vybranej položky ponuky.
    SelectionFade,
    /// Pohyb bublín s nápovedou.
    TooltipAnimation,
    /// Tieň ukazovateľa myši.
    CursorShadow,
    /// Tieň okien a ponúk.
    DropShadow,
    /// Obsah okna pri ťahaní; bez neho vidno iba obrys.
    DragFullWindows,
}

/// Zapnutie alebo vypnutie jednej voľby Prieskumníka.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExplorerOperation {
    /// Ktorá voľba.
    pub option: ExplorerOption,
    /// Či má byť zapnutá.
    pub enabled: bool,
}

/// Voľby Prieskumníka, ktoré Microsoft opisuje pri `SHGetSetSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExplorerOption {
    /// Zobrazovať prípony súborov známych typov.
    ShowFileExtensions,
}

/// Zvuková schéma. Inú než ZORA nenastavuje, človek by o svoje zvuky prišiel bez dôvodu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoundScheme {
    /// Bez zvukov.
    None,
}

/// Pole, do ktorého človek napíše nový názov, odkazy alebo domovskú stránku. Katalóg pole iba opisuje, hodnotu určiť nemôže.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextOperation {
    /// Čo sa pomenúva; podľa toho sa text overí.
    pub name: Named,
    /// Názov poľa.
    pub label: String,
    /// Čo sa doň smie napísať.
    pub hint: String,
    /// Príklad.
    pub example: String,
    /// Overený text, pozri [`crate::choice`]. Kým chýba, voľba nemení nič.
    #[serde(skip)]
    pub text: Option<String>,
}

/// Odkazy alebo domovská stránka v ďalšom prehliadači. Pole na ne má [`TextOperation`], kam sa zapíšu,
/// určuje [`crate::browsers`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserOperation {
    /// Čo sa zapíše; to isté ako v poli.
    pub name: Named,
    /// Do ktorého prehliadača.
    pub browser: Browser,
    /// Overený text z poľa. Kým chýba, voľba nemení nič.
    #[serde(skip)]
    pub text: Option<String>,
}

/// Zapamätanie údajov k serveru. Všetko určí človek, katalóg k nim nemá čo povedať.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkLoginOperation {
    /// Overené údaje, pozri [`crate::drive`]. Kým chýbajú, voľba nemení nič.
    #[serde(skip)]
    pub drive: Option<Drive>,
}

/// Sieťový adresár ako disk. Ktorý a pod akým písmenom, určí človek.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkDriveOperation {
    /// Príklad cesty.
    pub example: String,
    /// Overené údaje, pozri [`crate::drive`]. Kým chýbajú, voľba nemení nič.
    #[serde(skip)]
    pub drive: Option<Drive>,
}

/// Zákaz behu na pozadí pre jednu aplikáciu prihláseného konta.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundOperation {
    /// Názov pre človeka, napríklad „Počasie“.
    pub label: String,
    /// Rodinné meno balíka.
    pub package: String,
}

/// Vypnutie jednej položky, ktorá sa spúšťa po prihlásení.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupOperation {
    /// Ktorá položka.
    pub item: Item,
    /// Prečo ju ZORA nevypne. Vrátiť sa dá aj taká.
    pub guard: Option<&'static str>,
}

/// Úkony s vlastným kódom, ktoré sa nedajú vyjadriť inou operáciou. Tu je iba ich pevný zoznam;
/// kým pre úkon nie je kód, v katalógu ho nemá čo použiť.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpecialOperation {
    /// Bod obnovenia pred zmenami, pozri [`crate::restore_point`].
    RestorePoint,
    /// Odobratie starého protokolu SMB 1, pozri [`crate::smb1`].
    Smb1Removal,
    /// Vypnutie ochrany systému a zmazanie bodov obnovenia.
    SystemProtection,
}
