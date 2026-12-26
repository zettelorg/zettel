//! When to send a request again, and after how long.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{self, HeaderMap};

/// How often one request is repeated.
const REPEATS: u32 = 3;
/// For all repeats of a request together.
const ALL_WAITING: Duration = Duration::from_secs(30);
/// The first pause when the server names none. Each one after it is twice as long.
const FIRST_PAUSE: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub(crate) struct Patience {
    /// Whether the request may arrive twice: it only reads.
    is_repeatable: bool,
    repeats: u32,
    waited: Duration,
}

impl Patience {
    pub(crate) fn new(is_repeatable: bool) -> Self {
        Self {
            is_repeatable,
            repeats: 0,
            waited: Duration::ZERO,
        }
    }

    /// The pause before the next try. `None`: this answer is the last word. A request that was refused
    /// for coming too fast did nothing, so any may be repeated.
    pub(crate) fn after_answer(
        &mut self,
        status: StatusCode,
        headers: &HeaderMap,
    ) -> Option<Duration> {
        let may_help = status == StatusCode::TOO_MANY_REQUESTS
            || (status == StatusCode::SERVICE_UNAVAILABLE && self.is_repeatable);
        if !may_help {
            return None;
        }
        let asked = headers.get(header::RETRY_AFTER);
        let asked = asked.and_then(|seconds| seconds.to_str().ok()?.trim().parse().ok());
        self.pause(asked.map(Duration::from_secs))
    }

    /// The same after a connection that broke. Nobody knows whether the request arrived.
    pub(crate) fn after_loss(&mut self) -> Option<Duration> {
        self.is_repeatable.then(|| self.pause(None)).flatten()
    }

    fn pause(&mut self, asked: Option<Duration>) -> Option<Duration> {
        let pause = asked.unwrap_or(FIRST_PAUSE * 2_u32.pow(self.repeats));
        let waited = self.waited.checked_add(pause)?;
        if self.repeats == REPEATS || waited > ALL_WAITING {
            return None;
        }
        self.repeats += 1;
        self.waited = waited;
        Some(pause)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(seconds: &str) -> HeaderMap {
        HeaderMap::from_iter([(header::RETRY_AFTER, seconds.parse().unwrap())])
    }

    fn pauses(is_repeatable: bool, status: StatusCode, headers: &HeaderMap) -> Vec<Duration> {
        let mut patience = Patience::new(is_repeatable);
        std::iter::from_fn(|| patience.after_answer(status, headers)).collect()
    }

    const TOO_FAST: StatusCode = StatusCode::TOO_MANY_REQUESTS;
    const BUSY: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

    #[test]
    fn it_waits_as_long_as_it_is_told_but_not_for_ever() {
        let second = Duration::from_secs(1);
        assert_eq!(pauses(false, TOO_FAST, &asks("1")), [second; 3]);
        assert_eq!(pauses(false, TOO_FAST, &asks("12")), [12 * second; 2]);
        assert_eq!(pauses(false, TOO_FAST, &asks("31")).len(), 0);
        assert_eq!(
            pauses(false, TOO_FAST, &asks("18446744073709551615")).len(),
            0
        );
        let own = [second / 2, second, 2 * second];
        for unclear in [HeaderMap::new(), asks("Wed, 21 Oct 2026 07:28:00 GMT")] {
            assert_eq!(pauses(false, TOO_FAST, &unclear), own);
        }
    }

    #[test]
    fn only_a_request_that_reads_is_repeated_when_it_may_have_arrived() {
        assert_eq!(pauses(true, BUSY, &asks("1")).len(), 3);
        assert_eq!(pauses(false, BUSY, &asks("1")).len(), 0);
        assert_eq!(Patience::new(false).after_loss(), None);
        assert!(Patience::new(true).after_loss().is_some());
    }

    #[test]
    fn any_other_answer_is_the_last_word() {
        for status in [400, 401, 403, 404, 409, 500, 502, 504] {
            let status = StatusCode::from_u16(status).unwrap();
            assert_eq!(pauses(true, status, &asks("1")).len(), 0, "{status}");
        }
    }
}
