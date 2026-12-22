use std::path::Path;

use serde_json::Value;

// What output leaving the app hides unless the user asks for full paths: the home folder,
// which carries the user name, and disk encryption ids such as `luks-<uuid>`
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    home: Option<String>,
}

impl Redactor {
    pub fn new() -> Self {
        Self::with_home(dirs::home_dir().as_deref())
    }

    pub fn with_home(home: Option<&Path>) -> Self {
        let home = home
            .map(|h| h.to_string_lossy().trim_end_matches(['/', '\\']).to_owned())
            // "/" as home would turn every absolute path into "~"
            .filter(|h| h.len() > 1);
        Self { home }
    }

    pub fn text(&self, text: &str) -> String {
        let text = match &self.home {
            Some(home) => replace_home(text, home),
            None => text.to_owned(),
        };
        redact_luks(&text)
    }

    pub fn json(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.text(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.json(item)),
            Value::Object(map) => map.values_mut().for_each(|item| self.json(item)),
            _ => {}
        }
    }
}

// Only whole path components: "/home/ann" must not turn "/home/anna" into "~a"
fn replace_home(text: &str, home: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(home) {
        let after = &rest[at + home.len()..];
        let boundary = after.is_empty() || after.starts_with(['/', '\\', '"', '\'', ' ', ':', ')']);
        out.push_str(&rest[..at]);
        out.push_str(if boundary { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn redact_luks(text: &str) -> String {
    const PREFIX: &str = "luks-";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(PREFIX) {
        let after = &rest[at + PREFIX.len()..];
        let id_len = after
            .find(|c: char| !(c.is_ascii_hexdigit() || c == '-'))
            .unwrap_or(after.len());
        out.push_str(&rest[..at + PREFIX.len()]);
        out.push_str(if id_len > 0 { "…" } else { "" });
        rest = &after[id_len..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn hides_the_home_folder_and_encryption_ids() {
        let redactor = Redactor::with_home(Some(Path::new("/home/ann/")));
        assert_eq!(
            redactor.text("/home/ann/Downloads/m.gguf"),
            "~/Downloads/m.gguf"
        );
        assert_eq!(redactor.text("/home/ann"), "~");
        assert_eq!(redactor.text("/home/anna/m.gguf"), "/home/anna/m.gguf");
        assert_eq!(
            redactor.text("cannot read '/home/ann/x': denied"),
            "cannot read '~/x': denied"
        );
        assert_eq!(
            redactor.text("/dev/mapper/luks-90b95f4c-fbc4-4c2f-bd29-05a07b0bf5df"),
            "/dev/mapper/luks-…"
        );
        assert_eq!(redactor.text("luks-"), "luks-");

        let mut value = json!({ "model": { "path": "/home/ann/m.gguf", "layers": 36 }, "disks": [{ "name": "/dev/mapper/luks-ab12" }] });
        redactor.json(&mut value);
        assert_eq!(
            value,
            json!({ "model": { "path": "~/m.gguf", "layers": 36 }, "disks": [{ "name": "/dev/mapper/luks-…" }] })
        );

        let windows = Redactor::with_home(Some(Path::new(r"C:\Users\Ann")));
        assert_eq!(
            windows.text(r"C:\Users\Ann\models\m.gguf"),
            r"~\models\m.gguf"
        );
        assert_eq!(
            Redactor::with_home(Some(Path::new("/"))).text("/etc/x"),
            "/etc/x"
        );
    }
}
