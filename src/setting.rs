//! The settings this app can change. One type for all three, so checking, the change list and Undo are the same for each.
//! A password is never part of a setting, so nothing that is saved or shown can contain one.
use crate::reader::Start;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Startup { pub start: Start, pub delayed: bool }
#[derive(Clone, Debug, PartialEq)]
pub struct Login { pub account: String, /** May show windows. Only for Local System. */ pub desktop: bool }
/// Windows' numbers 0 to 4, in this order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step { Nothing, Restart, Reboot, Program, OwnRestart }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recovery {
    /// Seconds without a failure after which counting starts again. The largest number means never.
    pub reset: u32,
    /// What to do, and after how many milliseconds. Windows repeats the last one.
    pub steps: Vec<(Step, u32)>,
    /// The command line as stored.
    pub program: String,
    /// Sent before the computer restarts. As stored, so possibly "@file,-number".
    pub message: String,
    /// Also when it stops by itself with an error, not only when it crashes.
    pub on_errors: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Setting { Startup(Startup), Login(Login), Recovery(Recovery) }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { System, BuiltIn, Virtual, Managed, /** The only one with a password the person knows. */ Normal }
/// What kind of account this is, by its name alone.
pub fn kind_of(account: &str) -> Kind {
    match plain(account, "").as_str() {
        "localsystem" => Kind::System,
        r"nt authority\localservice" | r"nt authority\networkservice" => Kind::BuiltIn,
        a if a.starts_with(r"nt service\") => Kind::Virtual,
        a if a.ends_with('$') => Kind::Managed,
        _ => Kind::Normal,
    }
}
/// One way of writing each account. `pc` is this computer's name.
fn plain(account: &str, pc: &str) -> String {
    let (a, pc) = (account.trim().to_lowercase(), pc.to_lowercase());
    match a.as_str() {
        "" | "localsystem" | r".\localsystem" | r"nt authority\system" => "localsystem".into(),
        r"nt authority\local service" => r"nt authority\localservice".into(),
        r"nt authority\network service" => r"nt authority\networkservice".into(),
        _ => match a.strip_prefix(r".\") { Some(name) => format!(r"{pc}\{name}"), None if a.contains(['\\', '@']) => a, None => format!(r"{pc}\{a}") },
    }
}
impl Step {
    pub fn number(self) -> i32 { self as i32 }
    pub fn from_number(n: i64) -> Option<Step> { [Step::Nothing, Step::Restart, Step::Reboot, Step::Program, Step::OwnRestart].get(usize::try_from(n).ok()?).copied() }
}
impl Recovery {
    pub fn has(&self, step: Step) -> bool { self.steps.iter().any(|(s, _)| *s == step) }
    /// The steps without what makes no difference: delays before nothing, and repeats of the last one.
    fn short(&self) -> Vec<(Step, u32)> {
        let mut steps: Vec<_> = self.steps.iter().map(|&(s, ms)| (s, if s == Step::Nothing { 0 } else { ms })).collect();
        while steps.len() > 1 && steps[steps.len() - 1] == steps[steps.len() - 2] { steps.pop(); }
        if steps == [(Step::Nothing, 0)] { steps.clear(); }
        steps
    }
}
impl Setting {
    /// Also the name of the command that changes it.
    pub fn kind(&self) -> &'static str { match self { Setting::Startup(_) => "startup", Setting::Login(_) => "account", Setting::Recovery(_) => "recovery" } }
    /// The same effect, even if it is stored differently.
    pub fn same(&self, other: &Setting) -> bool { self.same_on(other, crate::accounts::computer()) }
    fn same_on(&self, other: &Setting, pc: &str) -> bool {
        match (self, other) {
            // Windows can keep an old delayed flag on types where it means nothing.
            (Setting::Startup(a), Setting::Startup(b)) => a.start == b.start && (a.start != Start::Automatic || a.delayed == b.delayed),
            (Setting::Login(a), Setting::Login(b)) => a.desktop == b.desktop && plain(&a.account, pc) == plain(&b.account, pc),
            (Setting::Recovery(a), Setting::Recovery(b)) => {
                let (x, y) = (a.short(), b.short());
                x == y && (x.is_empty() || a.reset == b.reset) && a.program == b.program && a.message == b.message && a.on_errors == b.on_errors
            }
            _ => false,
        }
    }
    /// Whether the app may set this. Windows can already hold settings that it may not.
    pub fn allowed(&self) -> bool {
        match self {
            Setting::Startup(_) => true,
            Setting::Login(l) => !l.account.trim().is_empty() && (!l.desktop || kind_of(&l.account) == Kind::System),
            Setting::Recovery(r) => !r.has(Step::Program) || !r.program.trim().is_empty(),
        }
    }
    pub fn to_json(&self) -> Value {
        match self {
            Setting::Startup(s) => json!({ "start": format!("{:?}", s.start), "delayed": s.delayed && s.start == Start::Automatic }),
            Setting::Login(l) => json!({ "account": l.account, "desktop": l.desktop }),
            Setting::Recovery(r) => json!({ "reset": r.reset, "steps": r.steps.iter().map(|(s, ms)| json!([s.number(), ms])).collect::<Vec<_>>(), "program": r.program, "message": r.message, "on_errors": r.on_errors }),
        }
    }
    /// None for anything unexpected.
    pub fn parse(kind: &str, v: &Value) -> Option<Setting> {
        let text = |k: &str, most: usize| v[k].as_str().filter(|t| !t.contains('\0') && t.chars().count() <= most).map(str::to_string);
        let number = |v: &Value| u32::try_from(v.as_u64()?).ok();
        Some(match kind {
            "startup" => {
                let start = match v["start"].as_str()? { "Automatic" => Start::Automatic, "Manual" => Start::Manual, "Disabled" => Start::Disabled, _ => return None };
                let delayed = v["delayed"].as_bool()?;
                if delayed && start != Start::Automatic { return None; }
                Setting::Startup(Startup { start, delayed })
            }
            "account" => Setting::Login(Login { account: text("account", 256)?, desktop: v["desktop"].as_bool()? }),
            "recovery" => {
                let steps = v["steps"].as_array().filter(|s| s.len() <= 100)?;
                let steps = steps.iter().map(|s| Some((Step::from_number(s[0].as_i64()?)?, number(&s[1])?))).collect::<Option<_>>()?;
                Setting::Recovery(Recovery { reset: number(&v["reset"])?, steps, program: text("program", 8000)?, message: text("message", 8000)?, on_errors: v["on_errors"].as_bool()? })
            }
            _ => return None,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn login(account: &str) -> Setting { Setting::Login(Login { account: account.into(), desktop: false }) }
    fn steps(steps: &[(Step, u32)]) -> Setting { Setting::Recovery(Recovery { reset: 60, steps: steps.to_vec(), ..Default::default() }) }
    use Step::*;

    #[test]
    fn kinds_of_accounts() {
        for system in ["LocalSystem", "", r".\LocalSystem", r"NT AUTHORITY\SYSTEM"] { assert_eq!(kind_of(system), Kind::System, "{system}"); }
        for built_in in [r"NT AUTHORITY\LocalService", r"nt authority\networkservice", r"NT AUTHORITY\Local Service"] { assert_eq!(kind_of(built_in), Kind::BuiltIn, "{built_in}"); }
        assert_eq!(kind_of(r"NT SERVICE\x"), Kind::Virtual);
        assert_eq!(kind_of(r"DOMAIN\x$"), Kind::Managed);
        for normal in [r".\Ann", "ann@example.com", r"DOMAIN\Ann"] { assert_eq!(kind_of(normal), Kind::Normal, "{normal}"); }
    }
    #[test]
    fn accounts_compare_by_meaning() {
        let same = |a: &str, b: &str| login(a).same_on(&login(b), "MYPC");
        for other in ["", r".\LocalSystem", r"NT AUTHORITY\SYSTEM", "localsystem"] { assert!(same("LocalSystem", other), "{other}"); }
        assert!(same(r".\Ann", r"MYPC\ann"));
        assert!(same(r"NT AUTHORITY\LocalService", r"NT AUTHORITY\LOCAL SERVICE"));
        assert!(!same(r".\Ann", r"OTHER\Ann"));
        assert!(!same("LocalSystem", r"NT AUTHORITY\LocalService"));
        assert!(!login("LocalSystem").same(&Setting::Login(Login { account: "LocalSystem".into(), desktop: true })));
    }
    #[test]
    fn repeated_last_steps_mean_the_same() {
        assert!(steps(&[(Restart, 1000)]).same(&steps(&[(Restart, 1000); 3])));
        assert!(!steps(&[(Restart, 1000)]).same(&steps(&[(Restart, 1000), (Nothing, 0)])));
        assert!(!steps(&[(Restart, 1000)]).same(&steps(&[(Restart, 1001)])));
    }
    #[test]
    fn a_delay_on_nothing_means_nothing() {
        assert!(steps(&[(Nothing, 5000)]).same(&steps(&[(Nothing, 0)])));
        assert!(steps(&[(Nothing, 5000)]).same(&Setting::Recovery(Recovery::default())), "without steps there is nothing to count");
        assert!(!steps(&[(Restart, 1)]).same(&Setting::Recovery(Recovery { reset: 61, steps: vec![(Restart, 1)], ..Default::default() })));
    }
    #[test]
    fn a_leftover_delayed_flag_is_ignored() {
        let s = |start, delayed| Setting::Startup(Startup { start, delayed });
        assert!(s(Start::Manual, true).same(&s(Start::Manual, false)));
        assert!(!s(Start::Automatic, true).same(&s(Start::Automatic, false)));
        assert!(!s(Start::Manual, false).same(&login("x")));
    }
    #[test]
    fn every_setting_comes_back() {
        let all = [
            Setting::Startup(Startup { start: Start::Automatic, delayed: true }), Setting::Login(Login { account: r".\Ann".into(), desktop: false }),
            Setting::Recovery(Recovery { reset: u32::MAX, steps: vec![(Nothing, 7), (Restart, 1500), (Reboot, 1), (Program, 2), (OwnRestart, 3)], program: "\"C:\\a b.exe\" /x".into(), message: "@x.dll,-5".into(), on_errors: true }),
        ];
        for (s, kind) in all.into_iter().zip(["startup", "account", "recovery"]) { assert_eq!(s.kind(), kind); assert_eq!(Setting::parse(kind, &s.to_json()), Some(s)); }
    }
    #[test]
    fn parse_refuses_anything_else() {
        let long = "x".repeat(257);
        let r = |steps: Value, program: &str| json!({ "reset": 1, "steps": steps, "program": program, "message": "", "on_errors": false });
        let many: Vec<_> = (0..101).map(|_| json!([1, 1])).collect();
        for (kind, bad) in [
            ("account", json!({ "account": long, "desktop": false })), ("account", json!({ "account": "a\0", "desktop": false })), ("account", json!({ "account": "a" })),
            ("recovery", r(json!(many), "")), ("recovery", r(json!([[5, 0]]), "")), ("recovery", r(json!([[1]]), "")), ("recovery", r(json!([[1, -1]]), "")), ("recovery", r(json!([[1, 4294967296u64]]), "")),
            ("recovery", r(json!([]), &"x".repeat(8001))), ("recovery", r(json!([]), "a\0")), ("recovery", json!({ "reset": 1, "steps": [] })),
            ("other", json!({ "account": "a", "desktop": false })), ("startup", json!({ "start": "Manual", "delayed": true })),
        ] { assert_eq!(Setting::parse(kind, &bad), None, "{kind} {bad}"); }
    }
    #[test]
    fn some_settings_exist_but_may_not_be_made() {
        let login = |account: &str, desktop| Setting::Login(Login { account: account.into(), desktop });
        assert!(login("LocalSystem", true).allowed() && login(r".\Ann", false).allowed());
        assert!(!login(r".\Ann", true).allowed() && !login("", false).allowed());
        assert!(!steps(&[(Program, 0)]).allowed(), "no program to run");
        assert!(Setting::Recovery(Recovery { steps: vec![(Program, 0)], program: "x".into(), ..Default::default() }).allowed());
    }
}