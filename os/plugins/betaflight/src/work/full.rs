//! The full backup and its way back, through Betaflight's own command line. Leaving that is a restart of the flight controller,
//! so each step here ends with connecting again: the same one, or none.

use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use tg_air::Question;

use super::{lock, Hand, Plan};
use crate::backup::{date, About, Backup};
use crate::change::Change;
use crate::cli::{self, Cli, Saved};
use crate::craft::Craft;
use crate::fc::{printed_uid, Identity};
use crate::find::{find, Found};
use crate::journal::Journal;
use crate::keep::store;
use crate::line::{Fault, Line};
use crate::list::Item;
use crate::settings::{bare, by_hand, commands, is_whole, Settings};
use crate::shelf::Shelf;

/// A flight controller needs 1 to 5 s for a restart, and USB a moment more.
pub(super) const RETURNS: Duration = Duration::from_secs(25);
const LOOK_AGAIN: Duration = Duration::from_millis(300);
/// In the goggles' own storage while a command line may be open, with the number of that flight controller in it.
const OPEN: &str = "command-line-open";
/// Said of a feature that this build of Betaflight does not have, with a capital from 2025.12 on.
const NOT_BUILT_IN: &str = "unavailable";
const LACKS: &str = "not in this Betaflight build";
const NAMED: usize = 3;
const STOPPED: &str = "Betaflight setup was switched off";

/// Everything that the flight controller has.
struct All {
    diff: String,
    dump: String,
}

/// What a restore came to.
#[derive(Debug, PartialEq)]
enum End {
    Restored {
        by_hand: usize,
        /// Of the backup, and not in this build of Betaflight.
        lacks: Vec<Item>,
    },
    NotSaved,
    /// These are neither as in the backup nor as before.
    Other(String),
}

impl End {
    fn told(self) -> Step<String> {
        match self {
            End::Restored { by_hand, lacks } => {
                let by_hand = (by_hand > 0).then(|| format!("{by_hand} to set by hand"));
                let lacks = (!lacks.is_empty()).then(|| format!("{LACKS}: {}", names(&lacks)));
                let except: Vec<String> = by_hand.into_iter().chain(lacks).collect();
                Ok(match except.is_empty() {
                    true => "Restored and verified".into(),
                    false => format!("Restored and verified, except {}", except.join(", and ")),
                })
            }
            End::NotSaved => {
                Err("Restore was not saved. The settings from before are active".into())
            }
            End::Other(names) => Err(format!(
                "Restored, but different: {names}. Restore again, or the settings from before"
            )),
        }
    }
}

/// Else this service cannot bring them back.
fn readable(diff: &str) -> Step<Vec<&str>> {
    commands(diff).map_err(|line| {
        let command = line.split(' ').next().unwrap_or_default();
        format!("Unknown command in the settings: {command}")
    })
}

/// Why nothing goes on, and whether the command line can still be left in the usual way.
type Step<T> = Result<T, String>;

fn told(fault: Fault) -> String {
    fault.text().into()
}

/// Twice: a letter lost on the way would be in the backup for good, and nothing else would tell.
fn all(cli: &mut Cli) -> Step<All> {
    let mut ask = |command| {
        let text = cli.ask(command).map_err(told)?;
        if is_whole(&text) && cli.ask(command).map_err(told)? == text {
            Ok(text)
        } else {
            Err(told(Fault::Strange))
        }
    };
    Ok(All {
        diff: ask("diff all")?,
        dump: ask("dump all")?,
    })
}

/// The features that this build does not have, as far as it says so: from 2025.12 on. Only asked for, nothing changes.
fn lacking(cli: &mut Cli) -> Step<Vec<String>> {
    let said = cli.ask("feature").map_err(told)?;
    let lacks = said
        .lines()
        .filter_map(|line| line.strip_prefix("Unavailable:"));
    let names = lacks.flat_map(str::split_whitespace);
    Ok(names.map(|name| format!("feature {name}")).collect())
}

/// "gyro_lpf1_static_hz, p_roll +4"
fn names(items: &[Item]) -> String {
    let named: Vec<&str> = items
        .iter()
        .take(NAMED)
        .map(|(name, _)| name.as_str())
        .collect();
    let more = items.len().saturating_sub(NAMED);
    let more = if more > 0 {
        format!(" +{more}")
    } else {
        String::new()
    };
    named.join(", ") + &more
}

impl Hand {
    fn doing(&self, what: &str) {
        lock(&self.seen).doing = what.into();
    }

    fn uid(&self) -> Option<String> {
        lock(&self.seen)
            .craft
            .as_ref()
            .map(|c| c.identity.uid.clone())
    }

    fn mark(&self) -> PathBuf {
        self.folder.join(OPEN)
    }

    /// Whose command line may be open.
    fn marked(&self) -> Option<String> {
        std::fs::read_to_string(self.mark()).ok()
    }

    /// This one answers. What is known of another one stays.
    pub(super) fn unmark(&self, uid: &str) {
        if self.marked().is_some_and(|m| m == uid) {
            // only looked at when a flight controller is silent: one too many does no harm
            let _ = std::fs::remove_file(self.mark());
        }
    }

    /// The only way into the command line: nothing armed, and a note for the case that the cable comes out.
    fn enter(&mut self, answered: Option<Question>) -> Step<Cli<'_>> {
        let uid = self.uid().ok_or(told(Fault::Gone))?;
        store(&self.folder, &self.mark(), &uid).map_err(|e| format!("Storage error: {e}"))?;
        let inbox = self.inbox.clone();
        let line = self.line.as_mut().ok_or(told(Fault::Gone))?;
        let mut change = Change {
            line,
            root: &self.root,
            answered,
            touched: false,
        };
        change.is_safe()?;
        Cli::enter(line, Box::new(move || inbox.is_ended())).map_err(told)
    }

    /// One that waits in its command line since the cable came out. What was not saved there goes.
    pub(super) fn free(&self, line: &mut Line) -> Option<&'static str> {
        if !cli::is_open(line).ok()? {
            return None;
        }
        let stays = Some("Flight controller in CLI mode. Disconnect USB and battery");
        // else it is somebody else's, or another flight controller: it may hold changes
        let Some(marked) = self.marked() else {
            return stays;
        };
        let mut cli = Cli::found(line);
        let own = cli.ask("mcu_id").ok().and_then(|said| printed_uid(&said));
        if own != Some(marked) {
            return stays;
        }
        cli.leave().map_or(stays, |()| Some("Restarting"))
    }

    /// The same one, after a restart that this service asked for. The page keeps its place.
    fn again(&mut self, own: &Identity) -> Step<()> {
        self.line = None;
        let end = Instant::now() + RETURNS;
        while Instant::now() < end && !self.inbox.is_ended() {
            sleep(LOOK_AGAIN);
            let Found::Line(path) = find(&self.root) else {
                continue;
            };
            let Ok(mut line) = Line::open(&path) else {
                continue;
            };
            let craft = match Craft::read(&mut line) {
                Ok(craft) => craft,
                Err(Fault::Silent) => {
                    self.free(&mut line);
                    continue;
                }
                Err(_) => continue,
            };
            if craft.identity != *own {
                break;
            }
            self.unmark(&own.uid);
            self.line = Some(line);
            lock(&self.seen).craft = Some(craft);
            return Ok(());
        }
        self.lose("");
        Err("Flight controller did not come back. Reconnect USB".into())
    }

    /// Reads everything, leaves with a restart. The flight controller is connected again only with `again`.
    fn read_all<T>(
        &mut self,
        answered: Option<Question>,
        read: impl FnOnce(&mut Cli) -> Step<T>,
    ) -> Step<T> {
        let mut cli = self.enter(answered)?;
        let all = read(&mut cli);
        let left = cli.leave().map_err(told);
        // what was read is whole, however it ended
        if let Err(e) = left {
            eprintln!("the command line stays open: {e}");
        }
        all
    }

    fn shelf(&self) -> Step<Shelf> {
        let shelf = Shelf::open(&self.root)?;
        shelf.prepare()?;
        Ok(shelf)
    }

    /// Everything to the card.
    pub(super) fn back_up(&mut self, craft: &Craft, answered: Option<Question>) -> Step<String> {
        self.doing("Full backup to SD card. Do not unplug");
        let shelf = self.shelf().map_err(failed)?;
        let all = self.read_all(answered, all);
        // while the flight controller restarts
        let saved = all.and_then(|all| {
            write_down(&shelf, craft, &all)?;
            Ok(match readable(&all.diff) {
                Ok(_) => "Saved and compared. SD card, folder Betaflight",
                Err(_) => "Saved and compared. Restore only with Betaflight Configurator",
            })
        });
        let back = self.again(&craft.identity);
        let saved = saved.map_err(failed)?;
        self.backed = Some(craft.identity.uid.clone());
        lock(&self.seen).backed = true;
        back.map_err(|why| format!("Backup saved. {why}"))?;
        Ok(saved.into())
    }

    pub(super) fn list(&self) -> Step<String> {
        lock(&self.seen).backups.clear();
        let list = Shelf::open(&self.root)?.list()?;
        let said = if list.is_empty() {
            "No backups on the SD card"
        } else {
            ""
        };
        lock(&self.seen).backups = list;
        Ok(said.into())
    }

    /// What a backup would change here. Nothing is written.
    pub(super) fn compare(
        &mut self,
        craft: &Craft,
        answered: Option<Question>,
        file: &str,
    ) -> Step<String> {
        let backup = self.load(craft, file)?;
        self.doing("Comparing with the backup. Do not unplug");
        let read = self.read_all(answered, |cli| Ok((all(cli)?, lacking(cli)?)));
        self.again(&craft.identity)?;
        let (all, lacks) = read?;
        let mut items = Settings::changes(&all.diff, &all.dump, &Settings::read(&backup.diff));
        if items.is_empty() {
            self.settle(craft);
            return Ok("Same settings as the backup. Nothing to restore".into());
        }
        if items.iter().all(|(name, _)| lacks.contains(name)) {
            self.settle(craft);
            let lacks = names(&items);
            return Ok(format!(
                "Same settings as the backup, except {LACKS}: {lacks}"
            ));
        }
        let by_hand = by_hand(&backup.diff);
        for (name, change) in &mut items {
            if lacks.contains(name) {
                *change = LACKS.into();
            }
            if by_hand.contains(name) {
                *change = "not possible, set by hand".into();
            }
        }
        lock(&self.seen).plan = Some(Plan {
            file: file.into(),
            about: backup.about,
            items,
            now: bare(&all.diff),
            to: backup.diff,
        });
        Ok(String::new())
    }

    fn load(&self, craft: &Craft, file: &str) -> Step<Backup> {
        let backup = Shelf::open(&self.root)?.load(file)?;
        match backup.about.refuses(&craft.identity) {
            Some(why) => Err(why),
            None => Ok(backup),
        }
    }

    /// Nothing of a restore is open any more, and the values from before it mean nothing now.
    fn settle(&self, craft: &Craft) {
        let uid = &craft.identity.uid;
        if let Err(e) = Journal::forget(&self.folder, uid) {
            eprintln!("the restore stays written down: {e}");
        }
        lock(&self.seen).restore = None;
    }

    pub(super) fn end_restore(&self, craft: &Craft) -> Step<String> {
        self.settle(craft);
        Ok("Settings kept as they are".into())
    }

    /// The whole way: what is there goes to the card first, then everything is sent, read back, and only then saved.
    pub(super) fn restore(
        &mut self,
        craft: &Craft,
        answered: Option<Question>,
        plan: &Plan,
    ) -> Step<String> {
        self.doing("Restoring. Do not unplug");
        let begun = lock(&self.seen).restore.clone();
        let backup = self.load(craft, &plan.file).map_err(nothing)?;
        if backup.diff != plan.to {
            return Err(nothing("Backup file changed since the comparison".into()));
        }
        let shelf = self.shelf().map_err(|why| nothing(failed(why)))?;
        let sent = self.send(craft, answered, plan, &shelf, begun.as_ref());
        let saved = match sent {
            Ok(saved) => saved,
            Err(why) => return Err(self.gave_up(craft, begun, why)),
        };
        // from here on nobody may say that nothing was changed
        lock(&self.seen).restore = Journal::load(&self.folder, &craft.identity.uid);
        let sure = if saved == Saved::Yes {
            "Saved, not verified yet"
        } else {
            "Not known whether the settings were saved"
        };
        let unsure = |why: String| format!("{why}. {sure}");
        self.again(&craft.identity).map_err(unsure)?;
        self.check(craft, answered).map_err(unsure)?.told()
    }

    /// Up to and with `save`. An error: nothing was kept.
    fn send(
        &mut self,
        craft: &Craft,
        answered: Option<Question>,
        plan: &Plan,
        shelf: &Shelf,
        begun: Option<&Journal>,
    ) -> Step<Saved> {
        let (folder, uid) = (self.folder.clone(), craft.identity.uid.clone());
        let inbox = self.inbox.clone();
        let commands = commands(&plan.to).map_err(String::from)?;
        let mut cli = self.enter(answered)?;
        let result = (|| {
            let now = all(&mut cli)?;
            readable(&now.diff)?;
            let other = Settings::changes(&now.diff, &now.diff, &Settings::read(&plan.now));
            if !other.is_empty() {
                return Err(format!("Changed since the comparison: {}", names(&other)));
            }
            Ok(now)
        })();
        let now = match result {
            Ok(now) => now,
            Err(why) => {
                let _ = cli.leave();
                return Err(why);
            }
        };
        let fresh = write_down(shelf, craft, &now).map_err(failed);
        // a second try leads back to what was there before the first, if that is on this card
        let first = begun
            .map(|b| b.before.clone())
            .filter(|file| shelf.load(file).is_ok());
        let before = fresh.map(|fresh| first.unwrap_or(fresh));
        let done = before.and_then(|before| {
            let journal = Journal {
                saving: begun.is_some(),
                target: plan.file.clone(),
                before,
                left_out: vec![],
            };
            let keep = |j: &Journal| {
                j.store(&folder, &uid)
                    .map_err(|e| format!("Storage error: {e}"))
            };
            keep(&journal)?;
            let mut left_out = by_hand(&plan.to);
            for command in commands {
                if inbox.is_ended() {
                    return Err(STOPPED.into());
                }
                let said = cli.ask(command).map_err(|fault| match fault {
                    Fault::Refused => format!("Rejected: {}", without_value(command)),
                    other => told(other),
                })?;
                if said.to_lowercase().contains(NOT_BUILT_IN) {
                    left_out.extend(Settings::read(command).names());
                }
            }
            let now = all(&mut cli)?;
            let mut wrong = Settings::changes(&now.diff, &now.dump, &Settings::read(&plan.to));
            // Betaflight switches these off at its start: what is there then counts
            wrong.retain(|(name, _)| !left_out.contains(name));
            if !wrong.is_empty() {
                return Err(format!("Not accepted: {}", names(&wrong)));
            }
            keep(&Journal {
                saving: true,
                left_out,
                ..journal
            })
        });
        if let Err(why) = done {
            let _ = cli.leave();
            return Err(why);
        }
        match cli.save() {
            Saved::No => Err("Save rejected by flight controller".into()),
            saved => Ok(saved),
        }
    }

    /// Before the save. The flight controller restarts with what it had, now or when it is found in its command line.
    fn gave_up(&mut self, craft: &Craft, begun: Option<Journal>, why: String) -> String {
        let uid = &craft.identity.uid;
        let back = self.again(&craft.identity);
        let settled = match &begun {
            Some(begun) => begun.store(&self.folder, uid),
            // it stays: the page tells it when a flight controller is back
            None if back.is_err() => Ok(()),
            None => Journal::forget(&self.folder, uid),
        };
        if let Err(e) = settled {
            eprintln!("the restore stays written down: {e}");
        }
        match back {
            Ok(()) => nothing(why),
            // an earlier one may have been saved
            Err(_) if begun.is_some() => "Restore interrupted. Settings unknown: do not fly before the check. Reconnect the flight controller".into(),
            Err(_) => "Restore interrupted before saving. Nothing is changed for good. Reconnect the flight controller".into(),
        }
    }

    pub(super) fn verify(&mut self, craft: &Craft, answered: Option<Question>) -> Step<String> {
        self.check(craft, answered)?.told()
    }

    /// Reads everything again: is it the backup, or what was there before? An error: nobody knows.
    fn check(&mut self, craft: &Craft, answered: Option<Question>) -> Step<End> {
        let Some(journal) = lock(&self.seen).restore.clone() else {
            return Err("No restore to check".into());
        };
        self.doing("Checking the settings. Do not unplug");
        let shelf = Shelf::open(&self.root)?;
        let target = shelf.load(&journal.target)?;
        let all = self.read_all(answered, all);
        self.again(&craft.identity)?;
        let all = all?;
        let differs = |b: &Backup| -> (Vec<Item>, Vec<Item>) {
            let all = Settings::changes(&all.diff, &all.dump, &Settings::read(&b.diff));
            let is_out = |(name, _): &Item| journal.left_out.contains(name);
            all.into_iter().partition(is_out)
        };
        let (mut lacks, wrong) = differs(&target);
        let end = if wrong.is_empty() {
            let by_hand = by_hand(&target.diff);
            lacks.retain(|(name, _)| !by_hand.contains(name));
            End::Restored {
                by_hand: by_hand.len(),
                lacks,
            }
        } else if shelf
            .load(&journal.before)
            .is_ok_and(|b| differs(&b).1.is_empty())
        {
            End::NotSaved
        } else {
            End::Other(names(&wrong))
        };
        if end != End::NotSaved {
            // the single values from before the restore mean nothing now
            self.forget(craft);
            lock(&self.seen).kept = None;
        }
        if !matches!(end, End::Other(_)) {
            self.settle(craft);
        }
        Ok(end)
    }

    /// A flight controller came back that had a restore open. Something for the page.
    pub(super) fn met_restore(&self) -> Option<String> {
        let uid = self.uid()?;
        let journal = Journal::load(&self.folder, &uid)?;
        if journal.saving {
            lock(&self.seen).restore = Some(journal);
            return None;
        }
        // it answers, so it has restarted: its memory was never written
        if let Err(e) = Journal::forget(&self.folder, &uid) {
            eprintln!("the restore stays written down: {e}");
        }
        Some("Restore interrupted before saving. The settings from before are active".into())
    }
}

fn write_down(shelf: &Shelf, craft: &Craft, all: &All) -> Step<String> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.map_or(0, |t| t.as_secs() as i64);
    let date = tg_sys::local_time(now).map_or("no date".into(), date);
    let name = craft.values.name.as_deref().unwrap_or("");
    let about = About::of(name, &craft.identity, date);
    shelf.save(&about, &all.diff, &all.dump)
}

/// The rest may be a name, and this goes into the log.
fn without_value(command: &str) -> &str {
    let end = command
        .find(" =")
        .or(command.strip_prefix("name ").map(|_| "name".len()));
    &command[..end.unwrap_or(command.len())]
}

fn failed(why: String) -> String {
    format!("Backup failed: {why}")
}

fn nothing(why: String) -> String {
    format!("{why}. Nothing changed")
}

#[cfg(test)]
#[path = "full_tests.rs"]
mod tests;
