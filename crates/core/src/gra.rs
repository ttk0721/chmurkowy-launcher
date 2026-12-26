//! Pilnowanie procesu gry i awaryjne zamykanie jej na prośbę gracza.
//!
//! Zawieszony Minecraft nie reaguje na krzyżyk w swoim oknie, a gracz nie ma
//! obowiązku wiedzieć, czym jest menedżer zadań. Launcher uruchomił grę,
//! więc to on może ją zamknąć.

use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Ile czasu dajemy grze na zamknięcie się po dobroci. Java zdąży wtedy
/// dokończyć zapis, a zawieszona i tak nie odpowie.
const CZAS_NA_WYJSCIE: Duration = Duration::from_secs(5);

/// Co ile zaglądamy, czy gra jeszcze działa i czy gracz nie prosi o koniec.
const CO_ILE: Duration = Duration::from_millis(200);

/// Czym skończyła się gra.
#[derive(Debug)]
pub struct Koniec {
    pub status: ExitStatus,
    /// Gracz zamknął ją z launchera — kod wyjścia nic wtedy nie znaczy.
    pub na_prosbe: bool,
}

/// Daje grze własną grupę procesów.
///
/// Gracz może w Ustawieniach podać opakowanie (`gamemoderun`, `firejail`…).
/// Nasz proces potomny to wtedy ono, a nie Java — bez grupy zamknęlibyśmy
/// samo opakowanie i zawieszona gra zostałaby na ekranie.
pub fn wydziel(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Czeka na koniec gry, a gdy `zamknij` zmieni się na `true` — kończy ją.
pub fn czekaj(gra: &mut Child, zamknij: &AtomicBool) -> std::io::Result<Koniec> {
    czekaj_z_limitem(gra, zamknij, CZAS_NA_WYJSCIE)
}

fn czekaj_z_limitem(
    gra: &mut Child,
    zamknij: &AtomicBool,
    limit: Duration,
) -> std::io::Result<Koniec> {
    let mut poproszona: Option<Instant> = None;
    loop {
        // Najpierw stan, potem sygnały: dopóki `try_wait` nie odebrał kodu
        // wyjścia, numer procesu na pewno nadal należy do gry.
        if let Some(status) = gra.try_wait()? {
            return Ok(Koniec {
                status,
                na_prosbe: poproszona.is_some(),
            });
        }
        if zamknij.load(Ordering::SeqCst) {
            match poproszona {
                None => {
                    popros(gra);
                    poproszona = Some(Instant::now());
                }
                Some(kiedy) if kiedy.elapsed() >= limit => zabij(gra),
                Some(_) => {}
            }
        }
        std::thread::sleep(CO_ILE);
    }
}

#[cfg(unix)]
fn sygnal(gra: &Child, numer: libc::c_int) {
    // Ujemny numer znaczy „cała grupa" — patrz [`wydziel`].
    unsafe { libc::kill(-(gra.id() as libc::pid_t), numer) };
}

#[cfg(unix)]
fn popros(gra: &mut Child) {
    sygnal(gra, libc::SIGTERM);
}

#[cfg(unix)]
fn zabij(gra: &mut Child) {
    sygnal(gra, libc::SIGKILL);
    let _ = gra.kill();
}

/// `/T` obejmuje procesy potomne, czyli Javę schowaną za opakowaniem.
#[cfg(windows)]
fn taskkill(gra: &Child, sila: bool) {
    use std::os::windows::process::CommandExt;
    // Bez tego na ekranie mignęłoby czarne okno konsoli.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new("taskkill");
    cmd.args(["/T", "/PID", &gra.id().to_string()]);
    if sila {
        cmd.arg("/F");
    }
    let _ = cmd.creation_flags(CREATE_NO_WINDOW).output();
}

#[cfg(windows)]
fn popros(gra: &mut Child) {
    taskkill(gra, false);
}

#[cfg(windows)]
fn zabij(gra: &mut Child) {
    taskkill(gra, true);
    let _ = gra.kill();
}

#[cfg(not(any(unix, windows)))]
fn popros(_gra: &mut Child) {}

#[cfg(not(any(unix, windows)))]
fn zabij(gra: &mut Child) {
    let _ = gra.kill();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(skrypt: &str) -> Child {
        let mut c = Command::new("sh");
        c.args(["-c", skrypt]);
        wydziel(&mut c);
        c.spawn().unwrap()
    }

    const KROTKO: Duration = Duration::from_millis(400);

    #[test]
    fn zwykle_wyjscie_zachowuje_kod() {
        let k = czekaj_z_limitem(&mut sh("exit 3"), &AtomicBool::new(false), KROTKO).unwrap();
        assert_eq!(k.status.code(), Some(3));
        assert!(!k.na_prosbe);
    }

    #[test]
    fn prosba_konczy_dzialajaca_gre() {
        let start = Instant::now();
        let k = czekaj_z_limitem(&mut sh("sleep 30"), &AtomicBool::new(true), KROTKO).unwrap();
        assert!(k.na_prosbe);
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    /// Sedno zgloszenia: zawieszona gra nie odpowiada na grzeczna prosbe.
    #[test]
    fn zawieszona_gra_tez_sie_zamyka() {
        let mut gra = sh("trap '' TERM; while :; do sleep 0.1; done");
        // Chwila, zeby powloka zdazyla zaczac ignorowac sygnal.
        std::thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        let k = czekaj_z_limitem(&mut gra, &AtomicBool::new(true), KROTKO).unwrap();
        assert!(k.na_prosbe);
        assert!(start.elapsed() >= KROTKO, "miala dostac czas na wyjscie");
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    /// Przy opakowaniu nasz potomek to nie Java. Zamkniecie musi objac takze
    /// proces, ktory opakowanie uruchomilo.
    #[test]
    fn zamkniecie_obejmuje_gre_za_opakowaniem() {
        let kat = tempfile::tempdir().unwrap();
        let plik = kat.path().join("pid");
        let mut gra = sh(&format!("sleep 30 & echo $! > '{}'; wait", plik.display()));
        let pid = loop {
            if let Ok(p) = std::fs::read_to_string(&plik)
                .unwrap_or_default()
                .trim()
                .parse::<i32>()
            {
                break p;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        czekaj_z_limitem(&mut gra, &AtomicBool::new(true), KROTKO).unwrap();
        // Osierocony proces sprzata dopiero init, wiec patrzymy na stan:
        // znikniety albo zombie znaczy „nie dziala".
        let koniec = Instant::now() + Duration::from_secs(5);
        loop {
            let stan = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            if stan.is_empty() || stan.contains(") Z ") {
                break;
            }
            assert!(Instant::now() < koniec, "gra nadal dziala: {stan}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
