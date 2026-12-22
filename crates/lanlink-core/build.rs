use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=LANLINK_BUILD_COMMIT");
    println!("cargo::rerun-if-env-changed=LANLINK_BUILD_TAG");

    let commit = env::var("LANLINK_BUILD_COMMIT").unwrap_or_else(|_| "unknown".to_owned());
    assert!(
        commit == "unknown"
            || (commit.len() == 40
                && commit
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))),
        "LANLINK_BUILD_COMMIT must be a full lowercase Git SHA or unknown"
    );
    let tag = env::var("LANLINK_BUILD_TAG").unwrap_or_else(|_| "unknown".to_owned());
    assert!(
        !tag.is_empty()
            && tag.len() <= 64
            && tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)),
        "LANLINK_BUILD_TAG must be a bounded safe label"
    );
    println!("cargo::rustc-env=LANLINK_BUILD_COMMIT={commit}");
    println!("cargo::rustc-env=LANLINK_BUILD_TAG={tag}");
    println!(
        "cargo::rustc-env=LANLINK_BUILD_TARGET={}",
        env::var("TARGET").expect("Cargo TARGET")
    );
    println!(
        "cargo::rustc-env=LANLINK_BUILD_PROFILE={}",
        env::var("PROFILE").expect("Cargo PROFILE")
    );
}
