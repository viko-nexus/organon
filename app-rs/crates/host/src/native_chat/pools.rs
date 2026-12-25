//! Account pools (phase 19 step 12): the chats of a provider share the logins in its pool. Fill
//! first keeps them on one login until it nears a limit; Spread divides them by the usage left.
//!
//! How a login is picked is adapted from OpenBot (provider-account-pool.ts at nightly-labs/openbot
//! 74c84ab), Copyright 2026 Synthetify Labs spółka z ograniczoną odpowiedzialnością, under the
//! PolyForm Noncommercial License 1.0.0
//! (<https://polyformproject.org/licenses/noncommercial/1.0.0>). Changed: a login whose usage is
//! all spent is never picked, and two folders of one account count as one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result};
use regex::Regex;
use serde_json::{Value, json};

use super::moves::{login_of, provider_of, same};
use super::now;
use crate::bridge::Bridge;
use crate::memory::store::write_private;
use crate::procedures::Ctx;

const MINUTE: i64 = 60 * 1000;
/// host-service asks the providers again when its last reading is this old.
const READ_EVERY: i64 = 5 * MINUTE;
/// host-service asks each provider for its usage when its last reading is 5 minutes old.
const QUOTA: Duration = Duration::from_secs(30);
/// A failed reading is tried again sooner.
const READ_AGAIN: i64 = MINUTE;
/// What a new chat waits for a reading; without one it starts on what is known.
const NEW_CHAT: Duration = Duration::from_secs(5);
/// Resets this close count as one, so that chats do not change logins over minutes.
const SAME_RESET: i64 = 10 * MINUTE;
/// How much larger another login's share must be before a chat moves there.
const MOVE_GAIN: f64 = 1.25;
/// How many percent less used another login must be when all are nearly full.
const LEAST_GAIN: f64 = 5.0;
/// The room of a login without a reading, when no other has one either.
const UNREAD_ROOM: f64 = 50.0;
/// The providers with more than one login.
const POOLED: [&str; 2] = ["claude", "codex"];

/// What the owner chose for one provider. One that is off keeps its choices for the next time.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Pool {
    pub(crate) enabled: bool,
    pub(crate) spread: bool,
    /// Profile folders the pool does not use; empty for the system login.
    pub(crate) left_out: Vec<String>,
}

impl Pool {
    fn parse(stored: &Value) -> Self {
        let left_out = stored["leftOut"].as_array().into_iter().flatten();
        Self {
            enabled: stored["enabled"] == true,
            spread: stored["strategy"] == "spread",
            left_out: left_out
                .filter_map(|folder| folder.as_str().map(str::to_owned))
                .collect(),
        }
    }

    fn strategy(&self) -> &'static str {
        if self.spread { "spread" } else { "fillFirst" }
    }
}

fn file(home: &Path) -> PathBuf {
    home.join("account-pools.json")
}

/// A missing or damaged file means no pools.
fn stored(home: &Path) -> Value {
    std::fs::read(file(home))
        .ok()
        .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// A usage window of the whole login, not of one model.
#[derive(Clone, Debug)]
struct Window {
    used: f64,
    resets_at: Option<i64>,
    minutes: Option<i64>,
}

impl Window {
    fn parse(window: &Value) -> Option<Self> {
        static LENGTH: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(\d+)([hd])\b").expect("valid pattern"));
        let label = window["label"].as_str().unwrap_or_default();
        let minutes = match window["id"].as_str().unwrap_or_default() {
            id if id.contains(':') || id.starts_with("seven_day_") => return None,
            "seven_day" => Some(7 * 24 * 60),
            _ if label == "Weekly" => Some(7 * 24 * 60),
            _ => LENGTH.captures(label).and_then(|length| {
                let count: i64 = length[1].parse().ok()?;
                Some(count * if &length[2] == "h" { 60 } else { 24 * 60 })
            }),
        };
        Some(Self {
            used: window["usedPercent"].as_f64()?,
            resets_at: window["resetsAt"]
                .as_str()
                .and_then(crate::procedures::iso_millis)
                .map(|at| at as i64),
            minutes,
        })
    }

    fn used(&self, now: i64) -> f64 {
        if self.resets_at.is_some_and(|at| at <= now) {
            0.0
        } else {
            self.used
        }
    }

    /// Where a login counts as full: short of the limit, so a running turn can still end.
    fn full(&self) -> f64 {
        match self.minutes {
            None => 90.0,
            Some(minutes) if minutes <= 24 * 60 => 85.0,
            Some(_) => 95.0,
        }
    }
}

/// An account as `usage.quota` lists it.
#[derive(Clone, Debug)]
pub(super) struct Login {
    pub(super) key: String,
    pub(super) agent: String,
    /// `switchableAccounts`: a chat can run on it.
    pub(super) usable: bool,
    /// Any of its windows is spent, also that of one model.
    pub(super) spent: bool,
    pub(super) is_default: bool,
    /// Billed by use, with no limit to share.
    api_key: bool,
    /// The account behind the login, which two folders can share.
    identity: Option<String>,
    windows: Vec<Window>,
}

impl Login {
    pub(super) fn parse(account: &Value) -> Option<Self> {
        let agent = account["agent"].as_str()?;
        let folder = account["selection"].as_str().unwrap_or_default();
        let windows = || account["windows"].as_array().into_iter().flatten();
        Some(Self {
            key: format!("{agent}:{folder}"),
            agent: agent.to_owned(),
            usable: !matches!(
                account["status"].as_str(),
                Some("signed_out" | "token_expired")
            ),
            spent: windows().any(|window| {
                window["usedPercent"]
                    .as_f64()
                    .is_some_and(|used| used >= 100.0)
            }),
            is_default: account["isDefault"] == true,
            api_key: account["credentialKind"] == "api_key",
            identity: account["quotaIdentity"].as_str().map(str::to_owned),
            windows: windows().filter_map(Window::parse).collect(),
        })
    }

    fn is(&self, other: &Self) -> bool {
        self.key == other.key
            || self.agent == other.agent
                && self.identity.is_some()
                && self.identity == other.identity
    }

    fn most_used(&self, now: i64) -> f64 {
        let used = self.windows.iter().map(|window| window.used(now));
        used.fold(0.0, f64::max)
    }

    fn open(&self, now: i64) -> bool {
        self.windows
            .iter()
            .all(|window| window.used(now) < window.full())
    }

    /// `None` without a reading.
    fn room(&self, now: i64) -> Option<f64> {
        let left = self.windows.iter().map(|w| w.full() - w.used(now));
        left.reduce(f64::min)
    }

    /// When its longest window starts again, for using up first what comes back first.
    fn longest_reset(&self, now: i64) -> i64 {
        let running = self.windows.iter().filter_map(|window| {
            let at = window.resets_at.filter(|at| *at > now)?;
            Some((window.minutes.unwrap_or_default(), at))
        });
        running
            .max_by_key(|(minutes, _)| *minutes)
            .map_or(i64::MAX, |(_, at)| at)
    }
}

fn least_used<'a>(logins: &[&'a Login], current: Option<&str>, now: i64) -> Option<&'a Login> {
    let best = logins.iter().copied().reduce(|best, login| {
        if login.most_used(now) < best.most_used(now) {
            login
        } else {
            best
        }
    })?;
    let stay = logins.iter().find(|l| current == Some(l.key.as_str()));
    Some(match stay {
        Some(stay) if stay.most_used(now) - best.most_used(now) < LEAST_GAIN => stay,
        _ => best,
    })
}

fn fill_first<'a>(open: &[&'a Login], current: Option<&str>, now: i64) -> Option<&'a Login> {
    open.iter().copied().reduce(|best, login| {
        let (at, first) = (login.longest_reset(now), best.longest_reset(now));
        if at.abs_diff(first) < SAME_RESET.unsigned_abs() {
            if current == Some(login.key.as_str()) {
                login
            } else {
                best
            }
        } else if at < first {
            login
        } else {
            best
        }
    })
}

fn spread<'a>(
    open: &[&'a Login],
    current: Option<&str>,
    now: i64,
    chats_on: impl Fn(&Login) -> usize,
) -> Option<&'a Login> {
    let read: Vec<f64> = open.iter().filter_map(|login| login.room(now)).collect();
    let unread = if read.is_empty() {
        UNREAD_ROOM
    } else {
        read.iter().sum::<f64>() / read.len() as f64
    };
    let share = |login: &Login| login.room(now).unwrap_or(unread) / (chats_on(login) + 1) as f64;
    let best = open.iter().copied().reduce(|best, login| {
        if share(login) > share(best) {
            login
        } else {
            best
        }
    })?;
    let stay = open.iter().find(|l| current == Some(l.key.as_str()));
    Some(match stay {
        Some(stay) if share(best) <= share(stay) * MOVE_GAIN => stay,
        _ => best,
    })
}

/// Who asks for a login.
#[derive(Default)]
pub(super) struct Asking<'a> {
    pub(super) session: Option<&'a str>,
    /// The login it is on, which wins a tie.
    pub(super) current: Option<&'a str>,
    /// Logins that will not do.
    pub(super) not: &'a [String],
    /// Nothing rather than a login that is nearly full.
    pub(super) open_only: bool,
}

#[derive(Default)]
struct Readings {
    logins: Vec<Login>,
    read_at: i64,
    reading: bool,
}

/// The logins chats run on: their usage, which of them failed, and who is on them.
pub(crate) struct Accounts {
    bridge: Option<Bridge>,
    /// This host's own quota reads, tried before the original's.
    quota: Option<Ctx>,
    home: Option<PathBuf>,
    readings: Mutex<Readings>,
    /// Provider keys no chat moves to, and until when.
    holds: Mutex<HashMap<String, i64>>,
    /// The key each running chat is on.
    chats: Mutex<HashMap<String, String>>,
    /// The keys whose folders have the owner's settings and conversations.
    prepared: Mutex<HashSet<String>>,
    saving: Mutex<()>,
}

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|held| held.into_inner())
}

impl Accounts {
    pub(super) fn new(bridge: Option<Bridge>, quota: Option<Ctx>, home: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            bridge,
            quota,
            home: home.map(PathBuf::from),
            readings: Mutex::default(),
            holds: Mutex::default(),
            chats: Mutex::default(),
            prepared: Mutex::default(),
            saving: Mutex::default(),
        })
    }

    pub(super) fn hold(&self, key: &str, until: i64) {
        let mut holds = locked(&self.holds);
        let held = holds.entry(key.to_owned()).or_insert(until);
        *held = until.max(*held);
    }

    pub(super) fn held(&self, key: &str) -> bool {
        let at = now();
        let holds = locked(&self.holds);
        holds
            .iter()
            .any(|(held, until)| same(held, key) && *until > at)
    }

    pub(super) fn sits(&self, session: &str, key: &str) {
        locked(&self.chats).insert(session.to_owned(), key.to_owned());
    }

    pub(super) fn leaves(&self, session: &str) {
        locked(&self.chats).remove(session);
    }

    pub(super) fn quota(&self) -> Option<&Ctx> {
        self.quota.as_ref()
    }

    /// The logins `usage.quota` lists, with their usage. None when it cannot say.
    pub(super) async fn read(&self) -> Vec<Login> {
        if self.bridge.is_none() && self.quota.is_none() {
            return Vec::new();
        }
        match logins(self.bridge.as_ref(), self.quota.as_ref()).await {
            Ok(logins) => {
                self.keep(logins.clone());
                logins
            }
            Err(error) => {
                eprintln!("[native-chat] usage could not be read: {error:#}");
                Vec::new()
            }
        }
    }

    fn keep(&self, mut logins: Vec<Login>) {
        let mut readings = locked(&self.readings);
        for login in &mut logins {
            // A login nobody used for hours cannot be read; what it last said still holds until
            // its windows start again.
            if login.windows.is_empty()
                && login.usable
                && let Some(last) = readings.logins.iter().find(|last| last.key == login.key)
            {
                login.windows = last.windows.clone();
            }
        }
        readings.logins = logins;
        readings.read_at = now();
    }

    /// Reads the usage again when the last reading is old, beside what runs.
    fn refresh(self: &Arc<Self>) {
        let mut readings = locked(&self.readings);
        if readings.reading || now() - readings.read_at < READ_EVERY {
            return;
        }
        readings.reading = true;
        let accounts = self.clone();
        tokio::spawn(async move {
            accounts.read().await;
            let mut readings = locked(&accounts.readings);
            readings.reading = false;
            let again = now() - READ_EVERY + READ_AGAIN;
            readings.read_at = readings.read_at.max(again);
        });
    }

    /// As `refresh`, and waits for the reading, also for one that already runs.
    async fn refreshed(self: &Arc<Self>) {
        self.refresh();
        let read = async {
            while locked(&self.readings).reading {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        };
        let _ = tokio::time::timeout(NEW_CHAT, read).await;
    }

    /// The owner's choices for a provider, also while its pool is off.
    fn chosen(&self, provider: &str) -> Pool {
        let home = self.home.as_deref();
        home.map(|home| Pool::parse(&stored(home)[provider]))
            .unwrap_or_default()
    }

    fn pool(&self, provider: &str) -> Option<Pool> {
        let pool = POOLED.contains(&provider).then(|| self.chosen(provider))?;
        pool.enabled.then_some(pool)
    }

    pub(super) fn pools(&self, provider: &str) -> bool {
        self.pool(provider).is_some()
    }

    /// The login of the provider's pool that `asking` should run on, by its key.
    pub(super) fn pick(&self, provider: &str, asking: &Asking<'_>) -> Option<String> {
        let pool = self.pool(provider)?;
        let at = now();
        let readings = locked(&self.readings);
        let mut logins: Vec<&Login> = readings
            .logins
            .iter()
            .filter(|login| login.agent == provider)
            .collect();
        let holds = locked(&self.holds).clone();
        let closed: Vec<&Login> = logins
            .iter()
            .copied()
            .filter(|login| {
                let folder = login_of(&login.key).unwrap_or_default();
                pool.left_out.contains(&folder)
                    || asking.not.iter().any(|key| same(key, &login.key))
                    // Not `held`: a chat on an API key holds its provider, which no login is on.
                    || holds.get(&login.key).is_some_and(|until| *until > at)
            })
            .collect();
        // Of two folders with one account, the chat's own stands for both.
        logins.sort_by_key(|login| asking.current != Some(login.key.as_str()));
        let mut seen = HashSet::new();
        logins.retain(|login| {
            login.usable
                && !login.api_key
                && login.most_used(at) < 100.0
                && !closed.iter().any(|closed| closed.is(login))
                && login.identity.as_ref().is_none_or(|id| seen.insert(id))
        });
        let open: Vec<&Login> = logins.iter().copied().filter(|l| l.open(at)).collect();
        let picked = if open.is_empty() {
            if asking.open_only {
                None
            } else {
                least_used(&logins, asking.current, at)
            }
        } else if pool.spread {
            let chats = locked(&self.chats);
            spread(&open, asking.current, at, |login| {
                let on = |key: &str| {
                    let mut known = readings.logins.iter();
                    known.any(|other| other.key == key && other.is(login))
                };
                let others = chats
                    .iter()
                    .filter(|(id, _)| asking.session != Some(id.as_str()));
                others.filter(|(_, key)| on(key)).count()
            })
        } else {
            fill_first(&open, asking.current, at)
        };
        picked.map(|login| login.key.clone())
    }

    /// Whether the pool has a better login for this chat's next message. Answers from the last
    /// reading, so that no message waits for a provider.
    pub(super) fn should_move(self: &Arc<Self>, session: &str, key: &str) -> bool {
        let provider = provider_of(key);
        if !self.pools(provider) {
            return false;
        }
        self.refresh();
        let asking = Asking {
            session: Some(session),
            current: Some(key),
            ..Asking::default()
        };
        self.pick(provider, &asking).is_some_and(|pick| pick != key)
    }

    /// The profile folder a new chat starts on, when its provider has a pool. `holder` sits on the
    /// login meanwhile, so that a chat starting beside it counts this one.
    pub(super) async fn for_new_chat(
        self: &Arc<Self>,
        provider: &str,
        holder: Option<&str>,
    ) -> Option<String> {
        if !self.pools(provider) {
            return None;
        }
        self.refreshed().await;
        let key = self.in_use(provider)?;
        if let Some(holder) = holder {
            self.sits(holder, &key);
        }
        if let Err(error) = self.prepare(&key).await {
            eprintln!("[native-chat] a new chat does not start on {key}: {error:#}");
            return None;
        }
        login_of(&key)
    }

    /// Where a new chat goes now.
    fn in_use(&self, provider: &str) -> Option<String> {
        let default = {
            let readings = locked(&self.readings);
            let mut logins = readings.logins.iter();
            logins
                .find(|login| login.agent == provider && login.is_default)
                .map(|login| login.key.clone())
        };
        let asking = Asking {
            current: default.as_deref(),
            ..Asking::default()
        };
        self.pick(provider, &asking)
    }

    /// `accountPools.get`, for the providers whose chats this host runs.
    pub(super) async fn shown(self: &Arc<Self>, runs: impl Fn(&str) -> bool) -> Value {
        self.refreshed().await;
        let pools: Vec<Value> = POOLED
            .into_iter()
            .filter(|provider| runs(provider))
            .map(|provider| {
                let pool = self.chosen(provider);
                // Spread has no one login that all new chats go to.
                let in_use = self.in_use(provider).filter(|_| !pool.spread);
                json!({"provider":provider,"enabled":pool.enabled,"strategy":pool.strategy(),
                    "leftOut":pool.left_out,"inUse":in_use.as_deref().and_then(login_of)})
            })
            .collect();
        json!({"pools":pools})
    }

    pub(super) fn save(&self, provider: &str, pool: &Pool) -> Result<()> {
        let home = self.home.as_deref().context("Organon is not ready yet")?;
        let _one = locked(&self.saving);
        let mut all = stored(home);
        let pools = all.as_object_mut().context("Not a list of pools")?;
        let value = json!({"enabled":pool.enabled,"strategy":pool.strategy(),
            "leftOut":pool.left_out});
        pools.insert(provider.to_owned(), value);
        Ok(write_private(&file(home), &serde_json::to_vec(&all)?)?)
    }

    /// Has host-service share the owner's settings and conversations with a login's folder, as it
    /// does for one that is made the default. Fails for a folder that is gone.
    pub(super) async fn prepare(&self, key: &str) -> Result<()> {
        let folder = login_of(key).unwrap_or_default();
        let Some(bridge) = self.bridge.as_ref().filter(|_| !folder.is_empty()) else {
            return Ok(());
        };
        if locked(&self.prepared).contains(key) {
            return Ok(());
        }
        let input = json!({"json":{"agent":provider_of(key),"selection":folder}});
        bridge
            .call("/trpc/usage.prepareAccount", &input, QUOTA)
            .await?;
        locked(&self.prepared).insert(key.to_owned());
        Ok(())
    }
}

/// `usage.quota` from this host's cache, else from the original.
pub(super) async fn logins(bridge: Option<&Bridge>, quota: Option<&Ctx>) -> Result<Vec<Login>> {
    if let Some(ctx) = quota
        && let Ok(accounts) = crate::procedures::quota_accounts(ctx).await
    {
        return Ok(accounts.iter().filter_map(Login::parse).collect());
    }
    let answer = bridge
        .context("Organon is not ready yet")?
        .call("/trpc/usage.quota", &json!({"json":{}}), QUOTA)
        .await?;
    let accounts = answer["json"].as_array().into_iter().flatten();
    Ok(accounts.filter_map(Login::parse).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * MINUTE;

    /// Its 5-hour and weekly windows: used, and hours until the reset.
    fn account(folder: &str, windows: &[(&str, i64, i64)]) -> Value {
        let windows: Vec<Value> = windows
            .iter()
            .map(|(id, used, hours)| {
                let label = if *id == "five_hour" {
                    "Session (5h)"
                } else {
                    "Weekly"
                };
                json!({"id":id,"label":label,"usedPercent":used,
                    "resetsAt":crate::js::iso_string(now() + hours * HOUR)})
            })
            .collect();
        json!({"agent":"claude","selection":(!folder.is_empty()).then_some(folder),
            "isDefault":folder.is_empty(),"status":"ok","windows":windows})
    }

    fn pool(spread: bool, accounts: &[Value]) -> (tempfile::TempDir, Arc<Accounts>) {
        let home = tempfile::tempdir().unwrap();
        let pools = Accounts::new(None, None, home.path().to_str());
        let on = Pool {
            enabled: true,
            spread,
            left_out: vec![],
        };
        pools.save("claude", &on).unwrap();
        pools.keep(accounts.iter().filter_map(Login::parse).collect());
        (home, pools)
    }

    fn pick(pools: &Accounts, current: &str) -> Option<String> {
        let asking = Asking {
            session: Some("me"),
            current: Some(current),
            ..Asking::default()
        };
        pools.pick("claude", &asking)
    }

    #[test]
    fn fill_first_uses_what_resets_first_until_it_is_nearly_full() {
        let week = |used, hours| ("seven_day", used, hours);
        let (_home, pools) = pool(
            false,
            &[
                account("", &[("five_hour", 10, 1), week(20, 100)]),
                account("/b", &[("five_hour", 84, 4), week(94, 30)]),
                account("/c", &[]),
            ],
        );
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:/b"));
        pools.keep(
            [
                account("", &[("five_hour", 10, 1), week(20, 100)]),
                account("/b", &[("five_hour", 85, 4), week(50, 30)]),
                account("/c", &[]),
            ]
            .iter()
            .filter_map(Login::parse)
            .collect(),
        );
        assert_eq!(pick(&pools, "claude:/b").as_deref(), Some("claude:"));
        // The window that filled it has started again.
        pools.keep(
            [
                account("", &[("five_hour", 10, 1), week(20, 100)]),
                account("/b", &[("five_hour", 99, -1), week(50, 30)]),
            ]
            .iter()
            .filter_map(Login::parse)
            .collect(),
        );
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:/b"));
    }

    #[test]
    fn chats_stay_where_they_are_on_a_tie() {
        let same = |folder| account(folder, &[("seven_day", 20, 100)]);
        let (_home, pools) = pool(false, &[same(""), same("/b")]);
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:"));
        assert_eq!(pick(&pools, "claude:/b").as_deref(), Some("claude:/b"));
    }

    #[test]
    fn spread_divides_chats_by_the_room_left() {
        let (_home, pools) = pool(
            true,
            &[
                account("", &[("seven_day", 15, 100)]),
                account("/b", &[("seven_day", 35, 100)]),
            ],
        );
        // 80 of room against 60.
        assert_eq!(pick(&pools, "none").as_deref(), Some("claude:"));
        pools.sits("one", "claude:");
        assert_eq!(pick(&pools, "none").as_deref(), Some("claude:/b"));
        pools.sits("me", "claude:/b");
        assert_eq!(pick(&pools, "claude:/b").as_deref(), Some("claude:/b"));
        pools.leaves("one");
        assert_eq!(pick(&pools, "claude:/b").as_deref(), Some("claude:"));
    }

    #[tokio::test]
    async fn starts_side_by_side_spread_over_the_logins() {
        let same = |folder| account(folder, &[("seven_day", 20, 100)]);
        let (_home, pools) = pool(true, &[same(""), same("/b")]);
        let first = pools.for_new_chat("claude", Some("starting:a")).await;
        let second = pools.for_new_chat("claude", Some("starting:b")).await;
        assert_ne!(first, second, "the second start counts the first");
        pools.leaves("starting:a");
        pools.leaves("starting:b");
        let alone = pools.for_new_chat("claude", None).await;
        assert_eq!(alone, pools.for_new_chat("claude", None).await);
    }

    #[test]
    fn a_closed_login_closes_every_folder_of_its_account() {
        let shared = |folder: &str, id: &str| {
            let mut account = account(folder, &[("seven_day", 10, 10)]);
            account["quotaIdentity"] = json!(id);
            account
        };
        let key = json!({"agent":"claude","selection":"/key","credentialKind":"api_key",
            "status":"ok","windows":[]});
        let spent = account("/spent", &[("seven_day", 100, 5)]);
        let logins = [
            shared("", "a"),
            shared("/same", "a"),
            shared("/b", "b"),
            key,
            spent,
        ];
        let (_home, pools) = pool(false, &logins);
        // What an API-key chat failed on says nothing about the logins.
        pools.hold("claude", now() + HOUR);
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:"));
        pools.hold("claude:", now() + HOUR);
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:/b"));
        let out = Pool {
            enabled: true,
            spread: false,
            left_out: vec!["/b".into()],
        };
        pools.save("claude", &out).unwrap();
        assert_eq!(pick(&pools, "claude:"), None);
        let off = Pool {
            enabled: false,
            ..out.clone()
        };
        pools.save("claude", &off).unwrap();
        assert_eq!(pools.chosen("claude"), off);
        assert!(!pools.should_move("me", "claude:"));
    }

    #[test]
    fn nearly_full_logins_are_used_only_when_nothing_is_open() {
        let (_home, pools) = pool(
            false,
            &[
                account("", &[("five_hour", 97, 1)]),
                account("/b", &[("five_hour", 90, 2)]),
                account("/c", &[("five_hour", 89, 2)]),
            ],
        );
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:/c"));
        assert_eq!(pick(&pools, "claude:/b").as_deref(), Some("claude:/b"));
        let open = Asking {
            open_only: true,
            ..Asking::default()
        };
        assert_eq!(pools.pick("claude", &open), None);
    }

    #[test]
    fn a_login_that_cannot_be_read_keeps_its_last_reading() {
        let (_home, pools) = pool(
            false,
            &[
                account("", &[("seven_day", 96, 20)]),
                account("/b", &[("seven_day", 10, 90)]),
            ],
        );
        let mut stale = account("", &[]);
        stale["status"] = json!("token_stale");
        let logins = [stale, account("/b", &[("seven_day", 10, 90)])];
        pools.keep(logins.iter().filter_map(Login::parse).collect());
        assert_eq!(pick(&pools, "claude:").as_deref(), Some("claude:/b"));
    }

    #[test]
    fn a_models_own_window_says_nothing_about_the_login() {
        let window = |id: &str, label: &str| {
            Window::parse(&json!({"id":id,"label":label,"usedPercent":1})).map(|w| w.minutes)
        };
        assert_eq!(window("five_hour", "Session (5h)"), Some(Some(300)));
        assert_eq!(window("seven_day", "Weekly"), Some(Some(10_080)));
        assert_eq!(window("secondary", "30d"), Some(Some(43_200)));
        assert_eq!(window("primary", "Limit"), Some(None));
        assert_eq!(window("seven_day_sonnet", "Weekly · Sonnet"), None);
        assert_eq!(window("weekly_scoped:Opus", "Weekly · Opus"), None);
    }
}
