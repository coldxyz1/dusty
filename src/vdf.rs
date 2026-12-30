//! A small reader for Valve's text KeyValues format (`.vdf`, `.acf`).

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Map(Vec<(String, Value)>),
}

impl Value {
    /// Looks a key up without regard to case, the way Steam does.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(entries) => entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Value::Text(_) => None,
        }
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Text(t) => Some(t),
            Value::Map(_) => None,
        }
    }

    pub fn number<T: std::str::FromStr>(&self, key: &str) -> Option<T> {
        self.text(key)?.trim().parse().ok()
    }

    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Map(entries) => entries,
            Value::Text(_) => &[],
        }
    }
}

enum Token {
    Text(String),
    Open,
    Close,
}

/// Parses a document. Damaged input gives whatever could be read before the damage.
pub fn parse(input: &str) -> Value {
    let mut tokens = tokenize(input).into_iter();
    Value::Map(read_map(&mut tokens, 0))
}

fn read_map(tokens: &mut impl Iterator<Item = Token>, depth: usize) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    while let Some(token) = tokens.next() {
        let key = match token {
            Token::Text(k) => k,
            Token::Close => break,
            Token::Open => continue,
        };
        match tokens.next() {
            Some(Token::Text(v)) => out.push((key, Value::Text(v))),
            Some(Token::Open) if depth < 64 => out.push((key, Value::Map(read_map(tokens, depth + 1)))),
            _ => break,
        }
    }
    out
}

fn tokenize(input: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        _ => s.push(c),
                    }
                }
                out.push(Token::Text(s));
            }
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_app_manifest() {
        let v = parse(
            "\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\t\"name\"\t\t\"Portal 2\"\n\t\"LastPlayed\"\t\t\"1700000000\"\n\t\"UserConfig\"\n\t{\n\t\t\"language\"\t\t\"english\"\n\t}\n}\n",
        );
        let app = v.get("appstate").unwrap();
        assert_eq!(app.number::<u32>("appid"), Some(620));
        assert_eq!(app.text("name"), Some("Portal 2"));
        assert_eq!(app.number::<i64>("LastPlayed"), Some(1_700_000_000));
        assert_eq!(app.get("UserConfig").unwrap().text("language"), Some("english"));
    }

    #[test]
    fn unescapes_windows_paths() {
        let v = parse(r#""libraryfolders" { "0" { "path" "D:\\Games\\Steam" } }"#);
        assert_eq!(v.get("libraryfolders").unwrap().get("0").unwrap().text("path"), Some(r"D:\Games\Steam"));
    }

    #[test]
    fn survives_damage() {
        assert_eq!(parse("\"a\" { \"b\" \"1").get("a").unwrap().text("b"), Some("1"));
        assert_eq!(parse("}}}{{{"), Value::Map(vec![]));
        parse(&"\"a\" {".repeat(10_000));
    }
}
