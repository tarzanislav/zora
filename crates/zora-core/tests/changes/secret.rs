//! Heslo prijme akýkoľvek text a nikdy ho nezopakuje v chybe.

use zora_core::secret::Secret;

#[test]
fn only_the_length_and_a_nul_are_refused() {
    let longest = "x".repeat(256);
    for good in ["", " ", "a\tb", "Ľ😀", longest.as_str()] {
        let secret = Secret::new(good).unwrap();
        let units = secret.units().strip_suffix(&[0]).unwrap();
        assert_eq!(String::from_utf16(units).unwrap(), good);
        assert_eq!(secret.is_empty(), good.is_empty());
    }
    assert!(Secret::new(&"x".repeat(257)).is_err());
    assert!(Secret::new("tajne\0").is_err());
}

#[test]
fn refused_input_is_never_repeated() {
    for wrong in ["48151623", r#"["48151623"]"#, r#""48151623\u0000""#, "null"] {
        let Err(error) = serde_json::from_str::<Secret>(wrong) else {
            panic!("prijalo sa {wrong}");
        };
        assert!(!error.to_string().contains("48151623"), "{error}");
    }
    assert!(serde_json::from_str::<Secret>("\"\"").unwrap().is_empty());
}
