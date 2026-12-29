//! Coalesce gateway activity into one payload-free status for the desktop shell.
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::watch;

const IDLE: Duration = Duration::from_secs(60);
const SMILE: Duration = Duration::from_millis(1500);
const ALERT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Expression {
    Normal,
    Working,
    Happy,
    Idle,
    Blocked,
    Exhausted,
}

#[derive(Clone, Copy)]
struct Activity {
    active: usize,
    last_activity: Instant,
    success: bool,
    alert: Option<(Expression, Instant)>,
}

impl Activity {
    fn new(now: Instant) -> Self {
        Self {
            active: 0,
            last_activity: now,
            success: false,
            alert: None,
        }
    }

    fn start(&mut self, now: Instant) {
        self.active += 1;
        self.last_activity = now;
        self.success = false;
    }

    fn finish(&mut self, now: Instant, success: bool) {
        self.active -= 1;
        self.last_activity = now;
        self.success = success;
        if success && matches!(self.alert, Some((Expression::Exhausted, _))) {
            self.alert = None;
        }
    }

    fn alert(&mut self, now: Instant, kind: Expression) {
        if kind == Expression::Exhausted && self.display(now).0 == Expression::Blocked {
            return;
        }
        self.last_activity = now;
        self.success = false;
        self.alert = Some((kind, now + ALERT));
    }

    fn display(&self, now: Instant) -> (Expression, Option<Instant>) {
        if let Some((kind, until)) = self.alert.filter(|(_, until)| now < *until) {
            return (kind, Some(until));
        }
        if self.active > 0 {
            return (Expression::Working, None);
        }
        if self.success && now < self.last_activity + SMILE {
            return (Expression::Happy, Some(self.last_activity + SMILE));
        }
        if now < self.last_activity + IDLE {
            return (Expression::Normal, Some(self.last_activity + IDLE));
        }
        (Expression::Idle, None)
    }
}

static ACTIVITY: LazyLock<watch::Sender<Activity>> =
    LazyLock::new(|| watch::Sender::new(Activity::new(Instant::now())));

pub(crate) struct Request {
    activity: watch::Sender<Activity>,
    pub(crate) success: bool,
}

impl Request {
    fn start(activity: &watch::Sender<Activity>) -> Self {
        activity.send_modify(|state| state.start(Instant::now()));
        Self {
            activity: activity.clone(),
            success: false,
        }
    }

    pub(crate) fn begin() -> Self {
        Self::start(&ACTIVITY)
    }

    #[cfg(test)]
    pub(crate) fn isolated() -> (Self, impl Fn() -> Expression) {
        let activity = watch::Sender::new(Activity::new(Instant::now()));
        (Self::start(&activity), move || {
            activity.borrow().display(Instant::now()).0
        })
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.activity
            .send_modify(|state| state.finish(Instant::now(), self.success));
    }
}

pub(crate) fn blocked() {
    ACTIVITY.send_modify(|state| state.alert(Instant::now(), Expression::Blocked));
}

pub(crate) fn exhausted() {
    ACTIVITY.send_modify(|state| state.alert(Instant::now(), Expression::Exhausted));
}

pub fn current() -> Expression {
    ACTIVITY.borrow().display(Instant::now()).0
}

pub async fn observe(mut publish: impl FnMut(Expression)) {
    let mut changes = ACTIVITY.subscribe();
    let mut previous = None;
    loop {
        // Release the watch read guard before calling into the native UI.
        let snapshot = *changes.borrow_and_update();
        let (expression, deadline) = snapshot.display(Instant::now());
        if previous != Some(expression) {
            publish(expression);
            previous = Some(expression);
        }
        if let Some(deadline) = deadline {
            tokio::select! {
                _ = changes.changed() => {},
                _ = tokio::time::sleep_until(deadline.into()) => {},
            }
        } else {
            let _ = changes.changed().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Expression::*;

    #[test]
    fn only_the_last_success_smiles_and_idle_waits_for_all_streams() {
        let now = Instant::now();
        let mut state = Activity::new(now);
        assert_eq!(state.display(now), (Normal, Some(now + IDLE)));
        assert_eq!(state.display(now + IDLE), (Idle, None));
        let later = now + IDLE;
        state.start(later);
        state.start(later);
        state.finish(later, true);
        assert_eq!(state.display(later + IDLE), (Working, None));
        let end = later + IDLE;
        state.finish(end, true);
        assert_eq!(state.display(end), (Happy, Some(end + SMILE)));
        assert_eq!(state.display(end + SMILE).0, Normal);
        assert_eq!(state.display(end + IDLE).0, Idle);
    }

    #[test]
    fn alerts_expire_and_ordinary_errors_or_cancellation_never_smile() {
        let now = Instant::now();
        let activity = watch::Sender::new(Activity::new(now));
        let request = Request::start(&activity);
        assert_eq!(activity.borrow().display(Instant::now()).0, Working);
        drop(request);
        assert_eq!(activity.borrow().display(Instant::now()).0, Normal);
        let mut state = Activity::new(now);
        state.start(now);
        state.alert(now, Exhausted);
        state.alert(now, Blocked);
        state.alert(now, Exhausted);
        state.finish(now, false);
        assert_eq!(state.display(now).0, Blocked);
        assert_eq!(state.display(now + ALERT).0, Normal);
        state.alert(now + ALERT, Exhausted);
        assert_eq!(state.display(now + ALERT).0, Exhausted);
        state.start(now + ALERT);
        state.finish(now + ALERT, true);
        assert_eq!(state.display(now + ALERT).0, Happy);
    }
}
