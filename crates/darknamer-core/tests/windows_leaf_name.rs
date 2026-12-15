use darknamer_core::{LegacyText, WindowsLeafNameError, validate_windows_leaf_name};

#[test]
fn accepts_legacy_utf16_leaf_names_without_normalizing_them() {
    let decomposed = LegacyText::from("한글.txt");
    assert_eq!(validate_windows_leaf_name(&decomposed), Ok(()));
}

fn check_leaf(name: &str, expected: Result<(), WindowsLeafNameError>) {
    assert_eq!(
        validate_windows_leaf_name(&LegacyText::from(name)),
        expected,
        "{name:?}"
    );
}

#[test]
fn rejects_windows_leaf_name_hazards() {
    use WindowsLeafNameError::{
        ContainsNul, ContainsSeparator, DotComponent, Empty, InvalidCharacter, TrailingDotOrSpace,
    };

    for (name, expected) in [
        ("", Empty),
        (".", DotComponent),
        ("..", DotComponent),
        ("a\0b", ContainsNul),
        ("a/b", ContainsSeparator),
        (r"a\b", ContainsSeparator),
        ("name.", TrailingDotOrSpace),
        ("name ", TrailingDotOrSpace),
        ("CON.", TrailingDotOrSpace),
        ("x/\0", ContainsNul),
        ("?/", ContainsSeparator),
        ("x? ", InvalidCharacter),
    ] {
        check_leaf(name, Err(expected));
    }
    for ch in ('\u{1}'..='\u{1f}').chain("<>:\"|?*".chars()) {
        check_leaf(&format!("a{ch}b"), Err(InvalidCharacter));
    }
}

#[test]
fn component_limit_counts_utf16_units() {
    let at_limit = format!("{}😀", "a".repeat(253));
    check_leaf(&at_limit, Ok(()));
    check_leaf(&format!("{at_limit}a"), Err(WindowsLeafNameError::TooLong));
    check_leaf(&"x".repeat(256), Err(WindowsLeafNameError::TooLong));
}

#[test]
fn reserved_stems_are_case_insensitive_and_extend_to_the_first_dot() {
    let reserved = Err(WindowsLeafNameError::ReservedDeviceName);
    for name in [
        "CON",
        "CON.txt",
        "con.txt",
        "PrN",
        "AUX",
        "NUL",
        "CLOCK$",
        "clock$.a.b",
    ] {
        check_leaf(name, reserved);
    }
    for prefix in ["COM", "LPT"] {
        for digit in "123456789¹²³".chars() {
            check_leaf(&format!("{prefix}{digit}"), reserved);
            check_leaf(
                &format!("{}{digit}.tar.gz", prefix.to_ascii_lowercase()),
                reserved,
            );
        }
    }
    for name in ["CONSOLE", "COM1A", "NULL", "COM10", "LPT10", "file.CON"] {
        check_leaf(name, Ok(()));
    }
}

#[test]
fn preserves_existing_endpoint_names_for_recovery() {
    // Windows 11 build 26300 (#318) mapped bare relative CONIN$ and CONOUT$ to
    // devices. Absolute spellings remained intact, as did COM0, LPT0 and CON .txt.
    // This shared check also applies to recorded endpoints during rollback.
    for name in ["COM0", "LPT0", "CONIN$", "CONOUT$", "CON .txt"] {
        check_leaf(name, Ok(()));
    }
}
