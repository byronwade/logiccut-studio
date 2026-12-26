//! Why a message got no answer: a code for the page, one plain sentence, and
//! nothing that Codex or ChatGPT wrote.
use super::{locate, models, vault, CANCELLED, SIGN_IN_CHANGED, TIMED_OUT};
use chrono::{DateTime, Local, TimeZone};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    Limit,
    Busy,
    Offline,
    SignedOut,
    TooLong,
    ModelGone,
    CodexOld,
    CodexMissing,
    Slow,
    Blocked,
    Other,
}
impl Code {
    fn words(self) -> &'static str {
        match self {
            Code::Limit => "You've reached your ChatGPT limit.",
            Code::Busy => "ChatGPT is busy.",
            Code::Offline => "No internet connection.",
            Code::SignedOut => "Sign in to ChatGPT again.",
            Code::TooLong => "This chat is too long to continue.",
            Code::Slow => "This took too long, so I stopped.",
            Code::Blocked => "The assistant tried something LogicCut does not allow.",
            // The first three come with their own words, which hold a name or a command.
            Code::ModelGone | Code::CodexOld | Code::CodexMissing | Code::Other => {
                "Chat could not finish this."
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// None when nothing went wrong: the person pressed Stop, or has to read
    /// something first.
    pub code: Option<Code>,
    pub text: String,
    /// When a used-up limit starts again, in seconds since 1970.
    pub resets_at: Option<i64>,
}
impl Problem {
    pub fn new(code: Code, text: impl Into<String>) -> Self {
        Self { code: Some(code), text: text.into(), resets_at: None }
    }
    /// For Studio's own sentences only. They reach the page word for word.
    pub fn says(text: impl Into<String>) -> Self {
        Self::new(Code::Other, text)
    }
    pub fn pause(text: impl Into<String>) -> Self {
        Self { code: None, text: text.into(), resets_at: None }
    }
    pub fn cancelled() -> Self {
        Self::pause(CANCELLED)
    }
    /// What the page gets.
    pub fn event(&self) -> Value {
        let mut event = json!({"type":"error","error":self.text});
        if let Some(code) = self.code {
            event["code"] = json!(code);
        }
        if let Some(at) = self.resets_at {
            event["resets_at"] = json!(at);
        }
        event
    }
    /// What Codex reports about a turn. The text can hold account details, so a
    /// few words in it are recognised and none is passed on.
    pub(super) fn reported(error: &Value, used: &models::Used, codex: &locate::Runtime) -> Self {
        // A refused request has it one step deeper.
        let info = error.get("codexErrorInfo").unwrap_or(&error["data"]["codexErrorInfo"]);
        let (kind, status) = match info.as_object().and_then(|o| o.iter().next()) {
            Some((kind, more)) => (kind.as_str(), more["httpStatusCode"].as_u64()),
            None => (info.as_str().unwrap_or(""), None),
        };
        let says = |part: &str| error["message"].as_str().is_some_and(|m| m.contains(part));
        let code = match (kind, status) {
            ("unauthorized", _) | (_, Some(401)) => Code::SignedOut,
            ("usageLimitExceeded", _) => Code::Limit,
            (spend, _) if spend.ends_with("SpendLimitExceeded") => Code::Limit,
            ("contextWindowExceeded", _) => Code::TooLong,
            ("modelNotFound", _) => Code::ModelGone,
            (
                "serverOverloaded" | "rateLimitExceeded" | "flexUnavailable"
                | "policyCapacityUnavailable" | "internalServerError",
                _,
            )
            | (_, Some(429 | 500..=599)) => Code::Busy,
            // No answer at all, so there is no status either.
            (
                "httpConnectionFailed" | "responseStreamConnectionFailed"
                | "responseStreamDisconnected" | "responseTooManyFailedAttempts",
                None,
            ) => Code::Offline,
            _ if says("requires a newer version of Codex") => Code::CodexOld,
            _ if says("is not supported when using Codex") || says("unknown model") => Code::ModelGone,
            _ if says("401 unauthorized") || says("401 Unauthorized") => Code::SignedOut,
            _ => Code::Other,
        };
        match code {
            Code::ModelGone => Self::new(code, format!("{} isn't available right now.", used.name)),
            Code::CodexOld => Self::new(code, models::too_old(&used.name, None, codex, "")),
            _ => code.into(),
        }
    }
    /// Adds what the account says about its limits. Codex does not always know
    /// that a limit was the reason.
    pub(super) fn with_limits(self, answer: &Value) -> Self {
        self.with_limits_at(answer, &Local::now())
    }
    fn with_limits_at<T: TimeZone>(self, answer: &Value, now: &DateTime<T>) -> Self
    where
        T::Offset: std::fmt::Display,
    {
        let limits = &answer["rateLimits"];
        let spent = limits["spendControlReached"] == true;
        let reached = self.code == Some(Code::Limit)
            || spent
            || answer["ordinaryUsageAllowed"] == false
            || limits["rateLimitReachedType"].is_string();
        if !reached {
            return self;
        }
        let full = |window: &&Value| window["usedPercent"].as_f64().is_some_and(|n| n >= 100.0);
        let windows = [&limits["primary"], &limits["secondary"]].into_iter().filter(full);
        let own = spent.then_some(&limits["individualLimit"]);
        let last = windows.chain(own).filter_map(|w| w["resetsAt"].as_i64()).max();
        Self::used_up(last, now)
    }
    fn used_up<T: TimeZone>(resets_at: Option<i64>, now: &DateTime<T>) -> Self
    where
        T::Offset: std::fmt::Display,
    {
        let mut problem = Self::from(Code::Limit);
        let at = resets_at.and_then(|at| now.timezone().timestamp_opt(at, 0).single());
        if let Some(at) = at.filter(|at| at > now) {
            problem.text += &format!(" It resets {}.", clock(&at, now));
            problem.resets_at = resets_at;
        }
        problem
    }
    /// A limit that was seen before, for the page. The words fit this moment, and
    /// nothing is left of it when its time is over.
    pub fn limit(&self) -> Value {
        self.limit_at(&Local::now())
    }
    fn limit_at<T: TimeZone>(&self, now: &DateTime<T>) -> Value
    where
        T::Offset: std::fmt::Display,
    {
        if self.resets_at.is_some_and(|at| at <= now.timestamp()) {
            return Value::Null;
        }
        json!({"reached":true,"resets_at":self.resets_at,"text":Self::used_up(self.resets_at, now).text})
    }
}
impl From<Code> for Problem {
    fn from(code: Code) -> Self {
        Self::new(code, code.words())
    }
}
/// Texts from the program's own parts. An unknown one says how the program
/// works, not what to do, so it is not shown.
impl From<String> for Problem {
    fn from(e: String) -> Self {
        match e.as_str() {
            CANCELLED => Self::cancelled(),
            TIMED_OUT => Code::Slow.into(),
            vault::RECONNECT => Code::SignedOut.into(),
            locate::NOT_ANSWERING => Self::new(Code::Slow, e),
            SIGN_IN_CHANGED | vault::DENIED | models::NONE => Self::says(e),
            _ if e == locate::missing() => Self::new(Code::CodexMissing, e),
            _ => Code::Other.into(),
        }
    }
}
/// "at 4:10 PM", with the day when that is not today.
pub(super) fn clock<T: TimeZone>(at: &DateTime<T>, now: &DateTime<T>) -> String
where
    T::Offset: std::fmt::Display,
{
    let time = at.format("%-I:%M %p");
    match (at.date_naive() - now.date_naive()).num_days() {
        0 => format!("at {time}"),
        1 => format!("tomorrow at {time}"),
        2..=6 => format!("on {} at {time}", at.format("%A")),
        _ => format!("on {} at {time}", at.format("%B %-d")),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_time_reads_like_a_clock() {
        let day = |d, h, m| chrono::Utc.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        let now = day(25, 13, 0);
        for (at, words) in [
            (day(25, 16, 10), "at 4:10 PM"),
            (day(26, 0, 5), "tomorrow at 12:05 AM"),
            (day(28, 9, 0), "on Monday at 9:00 AM"),
            (now + chrono::Days::new(9), "on January 3 at 1:00 PM"),
        ] {
            assert_eq!(clock(&at, &now), words);
        }
    }
    /// The answer of ChatGPT on the day when nobody could chat, in New York.
    #[test]
    fn the_used_up_week_of_december_25_is_told_in_one_sentence() {
        let answer = json!({"ordinaryUsageAllowed":false,"rateLimits":{
            "primary":{"usedPercent":100,"windowDurationMins":10080,"resetsAt":1798322407},"secondary":null,
            "rateLimitReachedType":"rate_limit_reached","spendControlReached":false,"planType":"promax"}});
        let zone = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        let now = zone.with_ymd_and_hms(2026, 12, 25, 14, 13, 0).unwrap();
        // The account decides, also without the name of the limit.
        let mut nameless = answer.clone();
        nameless["rateLimits"]["rateLimitReachedType"] = Value::Null;
        for answer in [answer, nameless] {
            for reported in [Code::Limit, Code::Other] {
                let problem = Problem::from(reported).with_limits_at(&answer, &now);
                assert_eq!(problem.event(), json!({"type":"error","code":"limit","resets_at":1798322407,
                    "error":"You've reached your ChatGPT limit. It resets tomorrow at 5:00 PM."}));
                // The same words a moment later, and none when the time is over.
                let limit = json!({"reached":true,"resets_at":1798322407,
                    "text":"You've reached your ChatGPT limit. It resets tomorrow at 5:00 PM."});
                assert_eq!(problem.limit_at(&now), limit);
                let morning = now + chrono::Duration::hours(20);
                assert_eq!(problem.limit_at(&morning)["text"], "You've reached your ChatGPT limit. It resets at 5:00 PM.");
                assert_eq!(problem.limit_at(&(now + chrono::Duration::hours(27))), Value::Null);
            }
        }
        // Without a time the page still learns that there is a limit.
        assert_eq!(Problem::from(Code::Limit).limit_at(&now),
            json!({"reached":true,"resets_at":null,"text":"You've reached your ChatGPT limit."}));
    }
    #[test]
    fn only_known_sentences_reach_the_person() {
        for (e, code, text) in [
            (TIMED_OUT, Some(Code::Slow), Code::Slow.words()),
            (vault::RECONNECT, Some(Code::SignedOut), "Sign in to ChatGPT again."),
            (locate::NOT_ANSWERING, Some(Code::Slow), locate::NOT_ANSWERING),
            (SIGN_IN_CHANGED, Some(Code::Other), SIGN_IN_CHANGED),
            (CANCELLED, None, CANCELLED),
            ("Account runtime rejected thread/start (-32600)", Some(Code::Other), Code::Other.words()),
        ] {
            let problem = Problem::from(e.to_owned());
            assert_eq!((problem.code, problem.text.as_str()), (code, text));
        }
    }
}
