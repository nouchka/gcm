//! Cluster mode: one line typed once is sent to several open sessions.

/// Text sent to each selected session for a typed line: the line followed by
/// a carriage return, as the original GCM did (the terminal runs the command).
pub fn payload(line: &str) -> String {
    format!("{line}\r")
}

/// Flips every selection.
pub fn invert(selected: &mut [bool]) {
    for s in selected.iter_mut() {
        *s = !*s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_ends_with_carriage_return() {
        assert_eq!(payload("ls -l"), "ls -l\r");
        assert_eq!(payload(""), "\r");
    }

    #[test]
    fn invert_flips_each_selection() {
        let mut s = vec![true, false, true];
        invert(&mut s);
        assert_eq!(s, vec![false, true, false]);
    }
}
