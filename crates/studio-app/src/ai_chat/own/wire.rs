//! One request at a time, without redirects. Stopping drops the connection.
//! Nothing a company answers is ever logged or shown.
use super::{store::Row, Arc, AtomicBool, Duration, Instant, Ordering, Value};
use reqwest::{header::HeaderValue, redirect::Policy, Client, Method};
use std::future::Future;

/// Why a request gave no answer. Each has one fixed sentence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cause {
    Refused,
    NoCredit,
    Busy,
    Offline,
    NotAllowed,
    Gone,
    Declined,
    TooLong,
    Format,
    Slow,
    Broken,
    Rejected,
    Moved,
    /// Ollama has no room for the model on this PC.
    Memory,
    /// The rest are about a program with its own sign-in. It is gone, too old or
    /// says nothing, nobody is signed in, the plan is used up until this second,
    /// somebody else would pay than before, this model is not in the plan, a company
    /// has set it up in a way that Studio cannot use, or it is not closed.
    Missing,
    Old,
    Silent,
    SignedOut,
    Limit(Option<i64>),
    Payer,
    Extra,
    Managed,
    Open,
    Cancelled,
}
impl Cause {
    pub fn sentence(self, name: &str) -> String {
        match self {
            Self::Refused => format!("{name} did not accept your key. Check it in Settings."),
            Self::NoCredit => format!("Your {name} account has no credit left or reached its limit. Nothing was changed."),
            Self::Busy => format!("{name} is busy. Try again in a moment."),
            Self::Offline | Self::Moved => format!("Studio could not reach {name}. Check your connection."),
            Self::NotAllowed => "Your key may not use this model. Choose another.".into(),
            Self::Gone => "This model is not available with your key any more. Choose another.".into(),
            Self::Declined => "The model declined this request. Nothing was changed.".into(),
            Self::TooLong => "The answer was too long and was cut off. Ask for less at once. Nothing was changed.".into(),
            Self::Format => "The model did not answer in a form Studio can use. Nothing was changed.".into(),
            Self::Slow => "The answer took too long. Nothing was changed.".into(),
            Self::Broken => "The answer stopped before it was complete. Nothing was changed. Try again.".into(),
            Self::Rejected => format!("{name} could not use this message. Try a shorter one, or choose another model. Nothing was changed."),
            Self::Memory => "This model needs more memory than this PC has free. Choose a smaller one. Nothing was changed.".into(),
            Self::Cancelled => "AI turn cancelled".into(),
            // program.rs has its own words for these.
            Self::Missing | Self::Old | Self::Silent | Self::SignedOut | Self::Limit(_) | Self::Payer | Self::Extra
            | Self::Managed | Self::Open => {
                format!("{name} could not answer. Nothing was changed.")
            }
        }
    }
    /// The new state of the key's card, when this says something about it.
    pub fn state(self) -> Option<&'static str> {
        match self {
            Self::Refused => Some("refused"),
            Self::NoCredit => Some("no_credit"),
            Self::Offline | Self::Moved => Some("offline"),
            Self::Missing => Some("missing"),
            Self::Old => Some("old"),
            Self::SignedOut => Some("signed_out"),
            Self::Payer => Some("payer"),
            Self::Managed => Some("managed"),
            _ => None,
        }
    }
}
pub(super) struct Call<'a> {
    pub row: &'a Row,
    pub path: &'a str,
    pub query: &'a [(&'a str, &'a str)],
    pub body: Option<Value>,
    pub until: Instant,
    pub cancel: Arc<AtomicBool>,
}
pub(super) enum Answer {
    Read,
    Failed(u16, Value),
}
/// Gets each piece of a good answer and says true when it has enough.
pub(super) type Sink<'a> = dyn FnMut(&[u8]) -> Result<bool, Cause> + 'a;

/// Looks at Stop and at the time limit ten times a second.
async fn wait<F: Future>(work: F, call: &Call<'_>) -> Result<F::Output, Cause> {
    let mut work = std::pin::pin!(work);
    loop {
        if call.cancel.load(Ordering::Acquire) {
            return Err(Cause::Cancelled);
        }
        let left = call
            .until
            .checked_duration_since(Instant::now())
            .ok_or(Cause::Slow)?;
        let pause = left.min(Duration::from_millis(100));
        if let Ok(done) = tokio::time::timeout(pause, work.as_mut()).await {
            return Ok(done);
        }
    }
}
fn client(address: &str) -> Result<Client, Cause> {
    let local = address.starts_with("http://");
    let mut builder = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .https_only(!local)
        .user_agent(concat!("LogicCut-Studio/", env!("CARGO_PKG_VERSION")));
    if local {
        builder = builder.no_proxy();
    }
    builder.build().map_err(|_| Cause::Offline)
}
pub(super) fn send(call: &Call, each: &mut Sink) -> Result<Answer, Cause> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Cause::Offline)?;
    let result = runtime.block_on(exchange(call, each));
    // A slow name lookup must not hold up Stop.
    runtime.shutdown_background();
    result
}
async fn exchange(call: &Call<'_>, each: &mut Sink<'_>) -> Result<Answer, Cause> {
    let row = call.row;
    let mut url =
        url::Url::parse(&format!("{}{}", row.address, call.path)).map_err(|_| Cause::Offline)?;
    if !call.query.is_empty() {
        url.query_pairs_mut().extend_pairs(call.query);
    }
    let method = if call.body.is_some() {
        Method::POST
    } else {
        Method::GET
    };
    let mut request = client(&row.address)?.request(method, url);
    for (name, value) in row.company.headers() {
        request = request.header(*name, *value);
    }
    if !row.secret.is_empty() {
        let (name, before) = row.company.sign();
        let mut value = HeaderValue::from_str(&format!("{before}{}", row.secret.expose()))
            .map_err(|_| Cause::Refused)?;
        value.set_sensitive(true);
        request = request.header(name, value);
    }
    if let Some(body) = &call.body {
        request = request.json(body);
    }
    let mut answer = wait(request.send(), call)
        .await?
        .map_err(|_| Cause::Offline)?;
    let status = answer.status().as_u16();
    if (300..400).contains(&status) {
        return Err(Cause::Moved);
    }
    let good = (200..300).contains(&status);
    let mut failed = vec![];
    loop {
        let piece = match wait(answer.chunk(), call).await? {
            Ok(Some(piece)) => piece,
            Ok(None) => break,
            Err(_) if good => return Err(Cause::Broken),
            Err(_) => break,
        };
        if good {
            if each(&piece)? {
                break;
            }
        } else {
            failed.extend_from_slice(&piece);
            if failed.len() > 65_536 {
                break;
            }
        }
    }
    Ok(if good {
        Answer::Read
    } else {
        Answer::Failed(
            status,
            serde_json::from_slice(&failed).unwrap_or(Value::Null),
        )
    })
}

/// Server-sent events, put together from pieces that can break anywhere.
#[derive(Default)]
pub(super) struct Events {
    lines: bool,
    line: Vec<u8>,
    data: Vec<u8>,
    total: usize,
}
const MAX_EVENT: usize = 4 * 1024 * 1024;
const MAX_STREAM: usize = 64 * 1024 * 1024;
impl Events {
    /// Ollama's own way: every line is one whole event.
    pub fn in_lines(lines: bool) -> Self {
        Self { lines, ..Self::default() }
    }
    pub fn feed(&mut self, bytes: &[u8], each: &mut Sink) -> Result<bool, Cause> {
        self.total += bytes.len();
        if self.total > MAX_STREAM {
            return Err(Cause::TooLong);
        }
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            self.line.extend_from_slice(part);
            if self.line.len() + self.data.len() > MAX_EVENT {
                return Err(Cause::TooLong);
            }
            if self.line.pop_if(|b| *b == b'\n').is_none() {
                break;
            }
            self.line.pop_if(|b| *b == b'\r');
            if self.lines {
                self.data = std::mem::take(&mut self.line);
                if self.finish(each)? {
                    return Ok(true);
                }
                continue;
            }
            if self.line.is_empty() {
                if self.finish(each)? {
                    return Ok(true);
                }
            } else if let Some(rest) = self.line.strip_prefix(b"data:") {
                if !self.data.is_empty() {
                    self.data.push(b'\n');
                }
                self.data
                    .extend_from_slice(rest.strip_prefix(b" ").unwrap_or(rest));
            }
            self.line.clear();
        }
        Ok(false)
    }
    /// Hands over what was collected for one event.
    fn finish(&mut self, each: &mut Sink) -> Result<bool, Cause> {
        let data = std::mem::take(&mut self.data);
        if data.is_empty() {
            Ok(false)
        } else {
            each(&data)
        }
    }
}
