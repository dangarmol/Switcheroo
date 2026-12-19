//! Plan limits for `list --usage`: the 5-hour session and weekly limits of a
//! claude.ai login. They come from the endpoint Claude Code itself asks, or
//! from the copy Claude Code caches in `.claude.json`: for the live login
//! while that copy is fresh, and for any login when asking fails.

use serde_json::{Value, json};

use crate::curl;
use crate::edits;
use crate::table::{Cell, Style};

const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
/// Claude Code's public OAuth client id.
const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const OAUTH_BETA: &str = "oauth-2025-04-20";

/// A token this close to expiring counts as expired.
const EXPIRY_MARGIN_MS: u64 = 60_000;

/// How long Claude Code's cached usage counts as current.
const FRESH_MS: u64 = 10 * 60_000;

/// Why a login's current limits are unknown.
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// Certain: there is no login, or Anthropic refused to renew it.
    LoggedOut,
    /// The access token has expired; a renewal may still work.
    Expired,
    /// Anthropic refused the access token; a renewal may still work.
    Rejected,
    Offline,
    RateLimited,
    /// Anything else, with the details.
    Failed(String),
}

impl Problem {
    fn from_curl(request: &str, err: curl::Error) -> Problem {
        match err {
            curl::Error::Connect(_) => Problem::Offline,
            curl::Error::Status { code: 429, .. } => Problem::RateLimited,
            err => Problem::Failed(format!("{request}: {err}")),
        }
    }

    /// How `list --usage` shows it: `✗` the login is gone, `!` it needs
    /// renewing, `?` it could not be checked.
    pub fn status(&self) -> (&'static str, Style) {
        match self {
            Problem::LoggedOut => ("✗ logged out", Style::Red),
            Problem::Expired => ("! login expired", Style::Yellow),
            Problem::Rejected => ("! login rejected", Style::Yellow),
            Problem::Offline => ("? offline", Style::Yellow),
            Problem::RateLimited => ("? too many requests", Style::Yellow),
            Problem::Failed(_) => ("? error", Style::Yellow),
        }
    }
}

impl From<String> for Problem {
    fn from(err: String) -> Problem {
        Problem::Failed(err)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    percent: f64,
    /// Unix time in seconds.
    resets_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub session: Option<Limit>,
    pub weekly: Option<Limit>,
}

/// The limits in a usage reply, or in Claude Code's cached copy of one.
fn parse(value: &Value) -> Option<Usage> {
    let limit = |name: &str| {
        Some(Limit {
            percent: value[name]["utilization"].as_f64()?,
            resets_at: value[name]["resets_at"].as_str().and_then(parse_time),
        })
    };
    let usage = Usage {
        session: limit("five_hour"),
        weekly: limit("seven_day"),
    };
    (usage.session.is_some() || usage.weekly.is_some()).then_some(usage)
}

/// The usage cached in a `.claude.json` and when it was fetched (Unix
/// milliseconds), unless it was left there by another account.
pub fn cached(claude_json: &[u8]) -> Option<(Usage, u64)> {
    let value: Value = serde_json::from_slice(claude_json).ok()?;
    let cache = &value["cachedUsageUtilization"];
    if cache["accountUuid"].as_str()? != edits::account_uuid(claude_json)? {
        return None;
    }
    Some((
        parse(&cache["utilization"])?,
        cache["fetchedAtMs"].as_u64()?,
    ))
}

/// The cached usage in a `.claude.json`, if Claude Code fetched it recently
/// enough to show as current. It refreshes it itself while it runs, and the
/// endpoint allows each account only a few requests.
pub fn fresh(claude_json: &[u8], now_ms: u64) -> Option<(Usage, u64)> {
    cached(claude_json).filter(|(_, fetched_at)| now_ms.saturating_sub(*fetched_at) < FRESH_MS)
}

/// Asks Anthropic for the limits of the login with this access token.
fn fetch(access_token: &str) -> Result<Usage, Problem> {
    let reply = curl::get(
        USAGE_URL,
        &[
            ("Authorization", &format!("Bearer {access_token}")),
            ("anthropic-beta", OAUTH_BETA),
        ],
    )
    .map_err(|err| match err {
        curl::Error::Status { code: 401, .. } => Problem::Rejected,
        err => Problem::from_curl(&format!("GET {USAGE_URL}"), err),
    })?;
    serde_json::from_slice(&reply)
        .ok()
        .and_then(|value| parse(&value))
        .ok_or_else(|| Problem::Failed(format!("GET {USAGE_URL}: the reply holds no limits")))
}

/// Whether a failed renewal says that the refresh token is no longer valid,
/// rather than that something is wrong with the request.
fn refuses_login(err: &curl::Error) -> bool {
    let curl::Error::Status { body, .. } = err else {
        return false;
    };
    let body: Value = serde_json::from_slice(body).unwrap_or_default();
    body["error"] == "invalid_grant" || body["error"]["type"] == "invalid_grant"
}

/// A saved `.credentials.json`.
pub struct Login(Value);

impl Login {
    /// `None` when the file holds no claude.ai login.
    pub fn parse(credentials: &[u8]) -> Option<Login> {
        let value: Value = serde_json::from_slice(credentials).ok()?;
        value["claudeAiOauth"]["accessToken"].as_str()?;
        Some(Login(value))
    }

    fn field(&self, name: &str) -> Option<&str> {
        self.0["claudeAiOauth"][name].as_str()
    }

    /// Whether the time in `field` has passed; not when there is none.
    fn passed(&self, field: &str, now_ms: u64) -> bool {
        self.0["claudeAiOauth"][field]
            .as_u64()
            .is_some_and(|at| at <= now_ms + EXPIRY_MARGIN_MS)
    }

    /// Asks Anthropic for this login's limits, unless it has expired.
    pub fn usage(&self, now_ms: u64) -> Result<Usage, Problem> {
        if !self.passed("expiresAt", now_ms) {
            fetch(self.field("accessToken").unwrap_or_default())
        } else if self.passed("refreshTokenExpiresAt", now_ms) {
            Err(Problem::LoggedOut)
        } else {
            Err(Problem::Expired)
        }
    }

    /// Whether both hold the same refresh token, so that renewing one would
    /// end the other.
    pub fn same_login(&self, other: &Login) -> bool {
        self.field("refreshToken") == other.field("refreshToken")
    }

    /// Asks Anthropic for new tokens. The old refresh token may stop working,
    /// so save the result at once.
    pub fn renew(&self, now_ms: u64) -> Result<Login, Problem> {
        let refresh_token = self.field("refreshToken").ok_or(Problem::LoggedOut)?;
        let body = json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
            "client_id": CLIENT_ID,
        });
        let request = format!("POST {TOKEN_URL}");
        let reply = curl::post_json(TOKEN_URL, &body.to_string()).map_err(|err| {
            if refuses_login(&err) {
                Problem::LoggedOut
            } else {
                Problem::from_curl(&request, err)
            }
        })?;
        self.with_renewal(&reply, now_ms)
            .ok_or_else(|| Problem::Failed(format!("{request}: the reply holds no new login")))
    }

    /// This login with the tokens from a renewal reply, all else unchanged.
    fn with_renewal(&self, reply: &[u8], now_ms: u64) -> Option<Login> {
        let reply: Value = serde_json::from_slice(reply).ok()?;
        let expiry = |name: &str| Some(json!(now_ms + reply[name].as_u64()? * 1000));
        let access_token = reply["access_token"].as_str()?;
        let expires_at = expiry("expires_in")?;

        let mut login = self.0.clone();
        let oauth = &mut login["claudeAiOauth"];
        oauth["accessToken"] = json!(access_token);
        oauth["expiresAt"] = expires_at;
        if let Some(refresh_token) = reply["refresh_token"].as_str() {
            oauth["refreshToken"] = json!(refresh_token);
        }
        if let Some(expires_at) = expiry("refresh_token_expires_in") {
            oauth["refreshTokenExpiresAt"] = expires_at;
        }
        Some(Login(login))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.to_string().into_bytes()
    }
}

/// One limit as `list --usage` shows it: a bar, the percentage used and the
/// time left until it resets.
pub fn describe(limit: Option<&Limit>, now_ms: u64) -> Cell {
    let Some(limit) = limit else {
        return Cell::new("-", Style::Dim);
    };
    let now = now_ms / 1000;
    if limit.resets_at.is_some_and(|at| at <= now) {
        // An old number, and the limit has started again since.
        return Cell::new(format!("{}    ? reset", bar(0.0)), Style::Dim);
    }
    let style = match limit.percent {
        100.0.. => Style::Purple,
        90.0.. => Style::Red,
        70.0.. => Style::Orange,
        50.0.. => Style::Yellow,
        _ => Style::Green,
    };
    let used = format!("{} {:>3.0}%", bar(limit.percent), limit.percent);
    let mut cell = Cell::new(used, style);
    if let Some(at) = limit.resets_at {
        cell.0
            .push((format!(" ↻ {}", duration(at - now)), Style::Dim));
    }
    cell
}

/// Ten blocks: any use shows at least one, and only 100% fills them all.
fn bar(percent: f64) -> String {
    let full = (percent / 10.0) as usize;
    let full = if percent > 0.0 { full.clamp(1, 10) } else { 0 };
    "█".repeat(full) + &"░".repeat(10 - full)
}

/// A duration in its two largest units, like `2d 11h`.
pub fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    let (days, hours) = (minutes / (24 * 60), minutes / 60 % 24);
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {}m", minutes % 60),
        _ => format!("{days}d {hours}h"),
    }
}

/// Unix seconds of an RFC 3339 time like `2026-12-19T01:30:00.123+00:00`.
fn parse_time(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) {
        return None;
    }

    let zone = text
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.get(0..1)? {
        "Z" => 0,
        sign @ ("+" | "-") => {
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6)?.parse().ok()?;
            let offset = hours * 3600 + minutes * 60;
            if sign == "+" { offset } else { -offset }
        }
        _ => return None,
    };

    // Days since 1970, counting years from March so a leap day comes last.
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second - offset).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(text: &str) -> Login {
        Login::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn parses_reset_times() {
        for (text, seconds) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2000-02-29T12:00:00Z", 951_825_600),
            ("2026-12-19T01:30:00+00:00", 1_797_643_800),
            ("2026-12-19T01:30:00.123456+00:00", 1_797_643_800),
            ("2026-12-19T03:30:00+02:00", 1_797_643_800),
            ("2026-12-18T20:30:00-05:00", 1_797_643_800),
        ] {
            assert_eq!(parse_time(text), Some(seconds), "{text}");
        }
        for text in [
            "",
            "soon",
            "2026-12-19",
            "2026-13-01T00:00:00Z",
            "2026-12-19T01:30:00",
        ] {
            assert_eq!(parse_time(text), None, "{text}");
        }
    }

    #[test]
    fn describes_limits() {
        let describe =
            |percent, resets_at| describe(Some(&Limit { percent, resets_at }), 1_000_000);
        assert_eq!(super::describe(None, 0), Cell::new("-", Style::Dim));
        assert_eq!(
            describe(0.0, None),
            Cell::new("░░░░░░░░░░   0%", Style::Green)
        );
        assert_eq!(
            describe(90.0, Some(1000)),
            Cell::new("░░░░░░░░░░    ? reset", Style::Dim)
        );
        assert_eq!(
            describe(53.0, Some(1000 + 6780)),
            Cell(vec![
                ("█████░░░░░  53%".into(), Style::Yellow),
                (" ↻ 1h 53m".into(), Style::Dim),
            ])
        );
    }

    #[test]
    fn fuller_limits_stand_out() {
        for (percent, style) in [
            (49.0, Style::Green),
            (50.0, Style::Yellow),
            (69.0, Style::Yellow),
            (70.0, Style::Orange),
            (89.0, Style::Orange),
            (90.0, Style::Red),
            (99.0, Style::Red),
            (100.0, Style::Purple),
        ] {
            let limit = Limit {
                percent,
                resets_at: None,
            };
            assert_eq!(describe(Some(&limit), 0).0[0].1, style, "{percent}");
        }
    }

    #[test]
    fn bars_are_never_empty_or_full_by_rounding() {
        for (percent, full) in [
            (0.0, 0),
            (1.0, 1),
            (53.0, 5),
            (99.0, 9),
            (100.0, 10),
            (120.0, 10),
        ] {
            assert_eq!(bar(percent).matches('█').count(), full, "{percent}");
            assert_eq!(bar(percent).chars().count(), 10, "{percent}");
        }
    }

    #[test]
    fn durations_use_two_units() {
        assert_eq!(duration(59), "0m");
        assert_eq!(duration(3599), "59m");
        assert_eq!(duration(3600), "1h 0m");
        assert_eq!(duration(2 * 86_400 + 11 * 3600 + 59), "2d 11h");
    }

    #[test]
    fn reads_the_cache_only_for_its_own_account() {
        let claude_json = |account: &str| {
            format!(
                r#"{{"oauthAccount":{{"accountUuid":"{account}"}},"cachedUsageUtilization":
                {{"fetchedAtMs":5,"accountUuid":"a","utilization":
                {{"five_hour":null,"seven_day":{{"utilization":92,"resets_at":null}}}}}}}}"#
            )
        };
        let (usage, at) = cached(claude_json("a").as_bytes()).unwrap();
        assert_eq!(at, 5);
        assert_eq!(usage.session, None);
        assert_eq!(usage.weekly.unwrap().percent, 92.0);

        assert_eq!(cached(claude_json("b").as_bytes()), None);
        assert_eq!(cached(b"{}"), None);
        assert_eq!(cached(b"not json"), None);
    }

    #[test]
    fn the_cache_is_fresh_for_ten_minutes() {
        let claude_json = br#"{"oauthAccount":{"accountUuid":"a"},"cachedUsageUtilization":
            {"fetchedAtMs":1000000,"accountUuid":"a","utilization":
            {"five_hour":{"utilization":5,"resets_at":null}}}}"#;
        let (usage, at) = fresh(claude_json, 1_000_000 + 599_999).unwrap();
        assert_eq!(at, 1_000_000);
        assert_eq!(usage.session.unwrap().percent, 5.0);
        assert_eq!(fresh(claude_json, 1_000_000 + 600_000), None);
        // A clock behind the cache still counts it as fresh.
        assert!(fresh(claude_json, 0).is_some());
        assert_eq!(fresh(b"{}", 1_000_000), None);
    }

    #[test]
    fn replies_without_limits_are_rejected() {
        assert_eq!(parse(&json!({"error": "x"})), None);
        assert_eq!(parse(&json!([])), None);
        assert_eq!(parse(&json!({"five_hour": {"utilization": "x"}})), None);
    }

    #[test]
    fn only_claude_logins_are_logins() {
        for text in ["not json", "{}", r#"{"claudeAiOauth":{}}"#] {
            assert!(Login::parse(text.as_bytes()).is_none(), "{text}");
        }
    }

    #[test]
    fn logins_expire_a_minute_early() {
        let login = login(
            r#"{"claudeAiOauth":{"accessToken":"a","expiresAt":100000,"refreshTokenExpiresAt":200000}}"#,
        );
        assert!(!login.passed("expiresAt", 39_999));
        assert!(login.passed("expiresAt", 40_000));
        assert!(!login.passed("missing", 40_000));
        // Neither asks Anthropic.
        assert_eq!(login.usage(40_000), Err(Problem::Expired));
        assert_eq!(login.usage(140_000), Err(Problem::LoggedOut));
    }

    #[test]
    fn renewal_replaces_only_what_the_reply_holds() {
        let old = login(
            r#"{"claudeAiOauth":{"accessToken":"a","refreshToken":"r","expiresAt":1,"refreshTokenExpiresAt":2,"scopes":["s"]},"x":1}"#,
        );

        let kept = old.with_renewal(br#"{"access_token":"b","expires_in":10}"#, 5000);
        assert_eq!(
            kept.unwrap().to_bytes(),
            br#"{"claudeAiOauth":{"accessToken":"b","refreshToken":"r","expiresAt":15000,"refreshTokenExpiresAt":2,"scopes":["s"]},"x":1}"#
        );
        let rotated = old.with_renewal(
            br#"{"access_token":"b","refresh_token":"q","expires_in":10,"refresh_token_expires_in":20}"#,
            5000,
        );
        assert_eq!(
            rotated.unwrap().to_bytes(),
            br#"{"claudeAiOauth":{"accessToken":"b","refreshToken":"q","expiresAt":15000,"refreshTokenExpiresAt":25000,"scopes":["s"]},"x":1}"#
        );

        for reply in ["not json", "{}", r#"{"access_token":"b"}"#] {
            assert!(old.with_renewal(reply.as_bytes(), 0).is_none(), "{reply}");
        }
    }
}
