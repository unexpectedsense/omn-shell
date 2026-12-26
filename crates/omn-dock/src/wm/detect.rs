//! The compositor detector: environment variables and one `stat` per candidate socket.
//!
//! Nothing here probes a socket, scans processes or runs a compositor command. The caller injects
//! the environment and the set of paths that exist, so every case runs with no session.

use std::path::{Path, PathBuf};

/// The compositor this session runs, as far as the environment says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Detected {
    Niri,
    Mango,
    Hyprland,
    NoWm,
}

/// Pick the backend from `env` and `exists`. The returned warnings are printed once, by the
/// caller, with the binary's prefix.
pub(crate) fn detect(
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&Path) -> bool,
) -> (Detected, Vec<String>) {
    let mut warnings = Vec::new();

    // 1. An explicit choice wins, valid signal or not: the user asked for it.
    if let Some(choice) = env("OMN_WM") {
        match choice.as_str() {
            "niri" => return (Detected::Niri, warnings),
            "hypr" => return (Detected::Hyprland, warnings),
            "mango" => return (Detected::Mango, warnings),
            "none" => return (Detected::NoWm, warnings),
            other => warnings.push(format!(
                "`OMN_WM={other}` is not niri, hypr, mango or none; reading the session instead"
            )),
        }
    }

    // 2. A compositor's own signal, in the fixed order, each path validated so a stale export
    //    from a compositor that is gone does not win.
    let mut valid: Vec<(Detected, &str)> = Vec::new();
    if let Some(socket) = hypr_socket(env)
        && exists(&socket)
    {
        valid.push((Detected::Hyprland, "Hyprland"));
    }
    if let Some(socket) = env("NIRI_SOCKET")
        && exists(Path::new(&socket))
    {
        valid.push((Detected::Niri, "niri"));
    }
    if let Some(socket) = env("MANGO_INSTANCE_SIGNATURE")
        && exists(Path::new(&socket))
    {
        valid.push((Detected::Mango, "Mango"));
    }
    if let Some((first, _)) = valid.first() {
        if valid.len() > 1 {
            let names: Vec<&str> = valid.iter().map(|(_, name)| *name).collect();
            let list = match names.as_slice() {
                [a, b] => format!("{a} and {b}"),
                [a, b, c] => format!("{a}, {b} and {c}"),
                _ => names.join(", "),
            };
            warnings.push(format!(
                "{list} validate; using {} (set `OMN_WM` to choose)",
                names[0]
            ));
        }
        return (*first, warnings);
    }

    // 3. The desktop name, when no signal survived.
    for key in [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ] {
        let Some(name) = env(key) else {
            continue;
        };
        let name = name.to_lowercase();
        if name.contains("hyprland") {
            return (Detected::Hyprland, warnings);
        }
        if name.contains("niri") {
            return (Detected::Niri, warnings);
        }
        if name.contains("mango") {
            return (Detected::Mango, warnings);
        }
    }

    // 4. Nothing matched: the dock is a launcher.
    warnings.push(
        "no window manager detected; pinned apps launch but running windows are unavailable"
            .to_owned(),
    );
    (Detected::NoWm, warnings)
}

/// Hyprland exports a signature, not a path: the second event socket is derived from it.
fn hypr_socket(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let runtime = env("XDG_RUNTIME_DIR")?;
    let signature = env("HYPRLAND_INSTANCE_SIGNATURE")?;
    Some(
        Path::new(&runtime)
            .join("hypr")
            .join(signature)
            .join(".socket2.sock"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |key| map.get(key).cloned()
    }

    fn exists(paths: &[&str]) -> impl Fn(&Path) -> bool {
        let set: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        move |path| set.iter().any(|candidate| candidate.as_path() == path)
    }

    fn one_warning(result: &(Detected, Vec<String>)) -> &str {
        assert_eq!(result.1.len(), 1, "{:?}", result.1);
        &result.1[0]
    }

    #[test]
    fn a_verified_signal_wins() {
        let socket = "/run/user/1000/niri.wayland-1.sock";
        let result = detect(&env(&[("NIRI_SOCKET", socket)]), &exists(&[socket]));
        assert_eq!(result.0, Detected::Niri);
        assert!(result.1.is_empty());

        let socket = "/run/user/1000/mango-1716.sock";
        let result = detect(
            &env(&[("MANGO_INSTANCE_SIGNATURE", socket)]),
            &exists(&[socket]),
        );
        assert_eq!(result.0, Detected::Mango);

        let socket = "/run/user/1000/hypr/abc_1/.socket2.sock";
        let result = detect(
            &env(&[
                ("XDG_RUNTIME_DIR", "/run/user/1000"),
                ("HYPRLAND_INSTANCE_SIGNATURE", "abc_1"),
            ]),
            &exists(&[socket]),
        );
        assert_eq!(result.0, Detected::Hyprland);
    }

    #[test]
    fn a_stale_path_falls_through_to_the_desktop_name() {
        let result = detect(
            &env(&[
                ("NIRI_SOCKET", "/run/user/1000/gone.sock"),
                ("XDG_CURRENT_DESKTOP", "niri"),
            ]),
            &exists(&[]),
        );
        assert_eq!(result.0, Detected::Niri);
        assert!(result.1.is_empty());
    }

    #[test]
    fn crossed_signals_take_the_fixed_order_and_name_both() {
        let result = detect(
            &env(&[
                ("NIRI_SOCKET", "/run/user/1000/niri.sock"),
                ("MANGO_INSTANCE_SIGNATURE", "/run/user/1000/mango.sock"),
            ]),
            &exists(&["/run/user/1000/niri.sock", "/run/user/1000/mango.sock"]),
        );
        assert_eq!(result.0, Detected::Niri);
        let warning = one_warning(&result).to_lowercase();
        assert!(
            warning.contains("niri") && warning.contains("mango"),
            "{warning}"
        );
    }

    #[test]
    fn three_crossed_signals_are_all_named() {
        let result = detect(
            &env(&[
                ("XDG_RUNTIME_DIR", "/run/user/1000"),
                ("HYPRLAND_INSTANCE_SIGNATURE", "abc_1"),
                ("NIRI_SOCKET", "/run/user/1000/niri.sock"),
                ("MANGO_INSTANCE_SIGNATURE", "/run/user/1000/mango.sock"),
            ]),
            &exists(&[
                "/run/user/1000/hypr/abc_1/.socket2.sock",
                "/run/user/1000/niri.sock",
                "/run/user/1000/mango.sock",
            ]),
        );
        assert_eq!(result.0, Detected::Hyprland);
        let warning = one_warning(&result).to_lowercase();
        for name in ["hyprland", "niri", "mango"] {
            assert!(warning.contains(name), "{warning}");
        }
    }

    #[test]
    fn an_override_wins_except_when_it_is_none() {
        let result = detect(
            &env(&[
                ("OMN_WM", "none"),
                ("NIRI_SOCKET", "/run/user/1000/niri.sock"),
            ]),
            &exists(&["/run/user/1000/niri.sock"]),
        );
        assert_eq!(result.0, Detected::NoWm);
        assert!(result.1.is_empty());

        let result = detect(&env(&[("OMN_WM", "hypr")]), &exists(&[]));
        assert_eq!(result.0, Detected::Hyprland);
    }

    #[test]
    fn an_unknown_override_warns_then_the_signals_decide() {
        let socket = "/run/user/1000/niri.sock";
        let result = detect(
            &env(&[("OMN_WM", "mangowc"), ("NIRI_SOCKET", socket)]),
            &exists(&[socket]),
        );
        assert_eq!(result.0, Detected::Niri);
        assert_eq!(result.1.len(), 1);
    }

    #[test]
    fn nothing_set_is_no_wm_with_one_warning() {
        let result = detect(&env(&[]), &exists(&[]));
        assert_eq!(result.0, Detected::NoWm);
        assert_eq!(result.1.len(), 1);
    }

    #[test]
    fn a_hypr_prefix_variable_is_never_a_signal() {
        let result = detect(
            &env(&[("HYPRSHOT_DIR", "/tmp/shots")]),
            &exists(&["/tmp/shots"]),
        );
        assert_eq!(result.0, Detected::NoWm);
    }
}
