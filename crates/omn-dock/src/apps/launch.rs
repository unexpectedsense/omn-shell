//! The arguments a `.desktop` entry's `Exec` line asks the dock to run.
//!
//! The Desktop Entry spec orders the work in three passes: the string escapes apply to the whole
//! value, the quoting rules then split that result into arguments, and only then are the field
//! codes expanded. Keeping the order is what makes a quoted `\t` stay a tab and a quoted `\$` stay
//! a dollar. `desktop.rs` keeps the raw value, so this module is the only unescaping pass.

use std::path::Path;

/// The arguments to run `exec` with, or `()` when the line cannot be followed exactly.
///
/// `name` fills `%c`, `icon` fills `%i` and `desktop` fills `%k`. A rejection is not fatal: the
/// caller falls back to running the raw `exec` through `sh -c`.
#[allow(dead_code)] // the launcher in the next task calls it
pub(crate) fn exec_argv(
    exec: &str,
    name: &str,
    icon: Option<&str>,
    desktop: &Path,
) -> Result<Vec<String>, ()> {
    let value = unescape_general(exec)?;
    let tokens = tokenise(&value)?;

    let mut argv = Vec::with_capacity(tokens.len());
    for token in &tokens {
        fields(token, name, icon, desktop, &mut argv)?;
    }
    if argv.is_empty() {
        return Err(());
    }
    Ok(argv)
}

/// The spec's string escapes, applied to the whole value whether it is quoted or not: `\\`, `\s`,
/// `\n`, `\t` and `\r`. Any other backslash, including a trailing one, leaves the line unusable.
fn unescape_general(value: &str) -> Result<String, ()> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('\\') => '\\',
            Some('s') => ' ',
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            _ => return Err(()),
        });
    }
    Ok(out)
}

/// Split the unescaped value on unquoted spaces, with `"` toggling the quoting.
///
/// Inside the quotes `\"`, `` \` ``, `\$` and `\\` stand for the character itself; any other
/// backslash is literal, because the general pass has already consumed the escapes it owns and
/// left `\t`-style leftovers that belong to the argument. Nothing else quotes: an apostrophe is an
/// ordinary character, so `it's` keeps its own. An unclosed quote is an error, and an empty
/// argument (`""`) is dropped.
fn tokenise(value: &str) -> Result<Vec<String>, ()> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quoted = false;
    let mut chars = value.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            ' ' if !quoted => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            '"' => quoted = !quoted,
            '\\' if quoted => match chars.next_if(|next| matches!(next, '"' | '`' | '$' | '\\')) {
                Some(escaped) => token.push(escaped),
                None => token.push('\\'),
            },
            _ => token.push(c),
        }
    }
    if quoted {
        return Err(());
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    Ok(tokens)
}

/// Expand one token's field codes into `argv`, in a single left-to-right walk.
///
/// `%i` is the only code that yields two arguments, so the spec's "on their own" rule is kept for
/// it alone: a token that is exactly `%i` becomes `--icon <icon>` (or nothing), and `%i` inside a
/// longer token rejects the line. The file and URL codes are simply dropped. A token left empty is
/// dropped, and appended text is never rescanned, so `%%f` is a literal `%f`.
fn fields(
    token: &str,
    name: &str,
    icon: Option<&str>,
    desktop: &Path,
    argv: &mut Vec<String>,
) -> Result<(), ()> {
    if token == "%i" {
        if let Some(icon) = icon.filter(|icon| !icon.is_empty()) {
            argv.push("--icon".to_owned());
            argv.push(icon.to_owned());
        }
        return Ok(());
    }

    let mut expanded = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            expanded.push(c);
            continue;
        }
        match chars.next().ok_or(())? {
            '%' => expanded.push('%'),
            'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' => {}
            'c' => expanded.push_str(name),
            'k' => expanded.push_str(desktop.to_str().ok_or(())?),
            // Only a token that is exactly `%i` may produce the two icon arguments.
            'i' => return Err(()),
            _ => return Err(()),
        }
    }
    if !expanded.is_empty() {
        argv.push(expanded);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn argv(exec: &str, name: &str, icon: Option<&str>) -> Result<Vec<String>, ()> {
        exec_argv(exec, name, icon, Path::new("/apps/fixture.desktop"))
    }

    #[test]
    fn plain_arguments_and_double_quotes_tokenise() {
        assert_eq!(
            argv("fixture --new", "Fixture", None).unwrap(),
            ["fixture", "--new"]
        );
        assert_eq!(
            argv("fixture \"a b\"", "Fixture", None).unwrap(),
            ["fixture", "a b"]
        );
        assert_eq!(argv("fixture \"\"", "Fixture", None).unwrap(), ["fixture"]);
        // A single quote is not one of the spec's quotes, so an apostrophe stays literal.
        assert_eq!(
            argv("fixture it's", "Fixture", None).unwrap(),
            ["fixture", "it's"]
        );
    }

    #[test]
    fn the_general_escapes_run_before_tokenising() {
        // `\s` is a space by the time the arguments split, so it separates `C:\tmp` and `dir`.
        assert_eq!(
            argv(r#"fixture C:\\tmp\sdir"#, "Fixture", None).unwrap(),
            ["fixture", "C:\\tmp", "dir"]
        );
        // Quoting happens after that pass, so a quoted `\t` is a tab inside one argument.
        assert_eq!(
            argv(r#"fixture "a\tb""#, "Fixture", None).unwrap(),
            ["fixture", "a\tb"]
        );
    }

    #[test]
    fn field_codes_expand_or_are_removed() {
        assert_eq!(argv("fixture %f %U", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(
            argv("fixture %i", "Fixture", Some("fixture-icon")).unwrap(),
            ["fixture", "--icon", "fixture-icon"]
        );
        assert_eq!(argv("fixture %i", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(
            argv("fixture %c %k", "Fixture App", None).unwrap(),
            ["fixture", "Fixture App", "/apps/fixture.desktop"]
        );
        assert_eq!(
            argv("fixture %d %D %n %N %v %m", "Fixture", None).unwrap(),
            ["fixture"]
        );
        assert_eq!(
            argv("fixture 100%%", "Fixture", None).unwrap(),
            ["fixture", "100%"]
        );
        assert_eq!(
            argv("fixture %%f", "Fixture", None).unwrap(),
            ["fixture", "%f"],
            "expanded once"
        );
    }

    #[test]
    fn an_unknown_code_or_an_empty_command_rejects_the_exec() {
        assert!(argv("fixture %z", "Fixture", None).is_err());
        assert!(argv("fixture %", "Fixture", None).is_err());
        assert!(argv("", "Fixture", None).is_err());
        assert!(argv("   ", "Fixture", None).is_err());
    }

    #[test]
    fn a_quoted_dollar_keeps_the_literal_dollar() {
        // The value holds `"\\$HOME"`; the general pass makes it `"\$HOME"`, then quoting makes
        // the argument `$HOME`.
        assert_eq!(
            argv(r#"fixture "\\$HOME""#, "Fixture", None).unwrap(),
            ["fixture", "$HOME"]
        );
        // A single `\$` is not one of the five string escapes, so the Exec is rejected and the
        // launch falls back to `sh -c`.
        assert!(argv(r#"fixture "\$HOME""#, "Fixture", None).is_err());
    }

    #[test]
    fn a_quoted_backslash_stays_literal_and_an_unclosed_quote_rejects_the_exec() {
        // The general pass leaves the `\t` of `C:\tmp`, and inside the quotes only the quoted
        // escapes are special, so the leftover backslash is kept.
        assert_eq!(
            argv(r#"fixture "C:\\tmp""#, "Fixture", None).unwrap(),
            ["fixture", "C:\\tmp"]
        );
        assert!(
            argv(r#"fixture "a b"#, "Fixture", None).is_err(),
            "an unclosed quote"
        );
        // A single quote is an ordinary character: it neither groups nor escapes.
        assert_eq!(
            argv("fixture 'a b'", "Fixture", None).unwrap(),
            ["fixture", "'a", "b'"]
        );
    }

    #[test]
    fn the_other_general_backslashes_reject_the_exec() {
        // `\"` and a backslash at end of line are outside the five escapes.
        assert!(argv(r#"fixture "a\"b""#, "Fixture", None).is_err());
        assert!(argv(r#"fixture a\"#, "Fixture", None).is_err());
    }

    #[test]
    fn a_code_inside_a_longer_token_follows_the_same_rules() {
        // A dropped code leaves its neighbours joined, and a trailing `%` rejects the line.
        assert_eq!(
            argv("fixture a%fb", "Fixture", None).unwrap(),
            ["fixture", "ab"]
        );
        assert!(argv("fixture 50%", "Fixture", None).is_err());
        // `%i` is the only code whose two arguments cannot sit inside a longer token.
        assert!(argv("fixture x%i", "Fixture", Some("fixture-icon")).is_err());
        assert_eq!(
            argv("fixture %i x", "Fixture", Some("fixture-icon")).unwrap(),
            ["fixture", "--icon", "fixture-icon", "x"]
        );
    }

    #[test]
    fn an_empty_icon_or_path_contributes_nothing() {
        assert_eq!(
            argv("fixture %i", "Fixture", Some("")).unwrap(),
            ["fixture"]
        );
        assert_eq!(
            exec_argv("fixture %k", "Fixture", None, Path::new("")).unwrap(),
            ["fixture"]
        );
    }
}
