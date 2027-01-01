//! Builds the page the window shows.
use crate::reader::Service;
use serde_json::{Value, json};

pub const SHELL: (u8, u8, u8) = (23, 24, 27);

/// What the page may do. Only scripts and styles that carry this start's nonce run, and nothing comes from the internet.
pub fn rules(nonce: &str) -> String {
    format!("default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
}
/// The whole page in one piece, with the list already inside. Every extra request would delay the first picture.
pub fn page(list: &Result<Vec<Service>, String>, nonce: &str) -> String {
    let list = match list {
        Ok(all) => Value::Array(all.iter().map(Service::to_json).collect()),
        Err(e) => json!({ "error": e }),
    };
    // "<" is escaped, so no service text can end the data block.
    let list = list.to_string().replace('<', "\\u003c");
    include_str!("../ui/index.html")
        .replace("%%STYLE%%", concat!(include_str!("../ui/base.css"), include_str!("../ui/app.css")))
        .replace("%%THEME%%", include_str!("../ui/theme.js"))
        .replace("%%APP%%", concat!(include_str!("../ui/model.js"), include_str!("../ui/actions.js"), include_str!("../ui/settings.js"), include_str!("../ui/app.js"), include_str!("../ui/update.js")))
        .replace("%%GUARD%%", &crate::guard::to_json().to_string())
        .replace("%%VERSION%%", env!("CARGO_PKG_VERSION"))
        .replace("%%NONCE%%", nonce)
        .replacen("%%LIST%%", &list, 1) // last, so service text is never searched
}
/// The page of the small window that installs or removes the app.
pub fn setup(what: &Value, nonce: &str) -> String {
    include_str!("../ui/setup.html")
        .replace("%%STYLE%%", concat!(include_str!("../ui/base.css"), include_str!("../ui/app.css"), include_str!("../ui/setup.css")))
        .replace("%%THEME%%", include_str!("../ui/theme.js"))
        .replace("%%APP%%", include_str!("../ui/setup.js"))
        .replace("%%SETUP%%", &what.to_string())
        .replace("%%NONCE%%", nonce)
}
/// "#rrggbb" to its parts.
pub fn color(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.trim().strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let part = |i| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some((part(0)?, part(2)?, part(4)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::Service;
    #[test]
    fn service_text_cannot_leave_the_data_block() {
        let html = page(&Ok(vec![Service { name: "</script><img src=x>".into(), ..Default::default() }]), "n");
        assert!(!html.contains("</script><img"));
    }
    #[test]
    fn service_text_is_not_searched_for_placeholders() {
        let html = page(&Ok(vec![Service { name: "%%NONCE%%".into(), ..Default::default() }]), "secret");
        assert!(html.contains("\"name\":\"%%NONCE%%\""));
    }
    #[test]
    fn no_placeholder_is_left() { assert!(!page(&Ok(vec![]), "n").contains("%%") && !setup(&json!({}), "n").contains("%%")); }
    #[test]
    fn a_failed_read_still_gives_a_page_with_the_reason() {
        assert!(page(&Err("Access is denied.".into()), "n").contains(r#"{"error":"Access is denied."}"#));
    }
    #[test]
    fn colors_are_read_and_anything_else_is_refused() {
        assert_eq!(color("#17181b"), Some((23, 24, 27)));
        for bad in ["", "17181b", "#17181", "#gggggg", "red", "#+1+1+1"] { assert_eq!(color(bad), None, "{bad}"); }
    }
}
