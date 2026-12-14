//! Tests of removing personal details (spec 117 T034, SC-005, research R9; spec 111 FR-021). The
//! values are arguments, so the Windows and Android cases run on every platform.

use super::*;

fn values(home: &str, user: &str, hosts: &[&str]) -> ScrubValues {
    ScrubValues {
        homes: vec![home.to_owned()],
        user: Some(user.to_owned()),
        hosts: hosts.iter().map(|host| (*host).to_owned()).collect(),
    }
}

fn linux() -> ScrubValues {
    values("/home/anna", "anna", &["anna-laptop", "Annas Laptop"])
}

#[test]
fn the_home_folder_becomes_a_tilde_on_every_platform() {
    let cases = [
        (
            "/home/anna",
            "open /home/anna/notes.txt failed",
            "open ~/notes.txt failed",
        ),
        ("/Users/anna", "at /Users/anna/Library/x", "at ~/Library/x"),
        (
            r"C:\Users\Anna",
            r"read C:\Users\Anna\Documents\a.txt",
            r"read ~\Documents\a.txt",
        ),
        (
            r"C:\Users\Anna",
            "read C:/Users/Anna/Documents/a.txt",
            "read ~/Documents/a.txt",
        ),
        (r"C:\Users\Anna", r"read c:\users\anna\x", r"read ~\x"),
        (
            "/data/user/0/space.haex.vault",
            "file /data/user/0/space.haex.vault/files/v.db",
            "file ~/files/v.db",
        ),
    ];
    for (home, text, want) in cases {
        assert_eq!(scrub(text, &values(home, "zz", &[])), want, "{home}");
    }
}

#[test]
fn a_home_folder_is_not_found_inside_a_longer_name() {
    let scrubbed = scrub("/home/annabel/x and /home/anna", &linux());
    assert_eq!(scrubbed, "/home/annabel/x and ~");
}

#[test]
fn the_user_name_is_removed_as_a_word_only() {
    let scrubbed = scrub(
        "Anna saved; annabel and hanna stay; anna_notes, (anna)",
        &linux(),
    );
    assert_eq!(
        scrubbed,
        "<user> saved; annabel and hanna stay; <user>_notes, (<user>)"
    );
}

#[test]
fn host_and_device_name_become_host_and_the_longer_value_goes_first() {
    let scrubbed = scrub("sync from anna-laptop to Annas Laptop by anna", &linux());
    assert_eq!(scrubbed, "sync from <host> to <host> by <user>");
}

#[test]
fn each_value_is_also_found_url_encoded() {
    let text = "GET /x?path=%2Fhome%2Fanna%2Fa.txt&from=Annas%20Laptop&by=Annas+Laptop&u=anna%40example.org";
    let scrubbed = scrub(text, &linux());
    assert_eq!(
        scrubbed,
        "GET /x?path=~%2Fa.txt&from=<host>&by=<host>&u=<email>"
    );
}

#[test]
fn network_addresses_become_address() {
    let cases = [
        ("from 192.168.1.20:8080 on", "from <address>:8080 on"),
        (
            "peer fe80::1ff:fe23:4567:890a and [2001:db8::1]:443",
            "peer <address> and [<address>]:443",
        ),
        ("v4 in v6 ::ffff:10.0.0.7.", "v4 in v6 <address>."),
        (
            "mac 3c:22:fb:0a:1b:2c or 3C-22-FB-0A-1B-2C",
            "mac <address> or <address>",
        ),
        (
            "encoded fe80%3A%3A1 and 3c%3A22%3Afb%3A0a%3A1b%3A2c",
            "encoded <address> and <address>",
        ),
    ];
    for (text, want) in cases {
        assert_eq!(scrub(text, &linux()), want, "{text}");
    }
}

#[test]
fn what_only_looks_like_an_address_stays() {
    let text = "at 07:02:02.000 version 3.2.1, 999.1.1.1, Error:a:b, cafe";
    assert_eq!(scrub(text, &linux()), text);
}

#[test]
fn e_mail_addresses_become_email() {
    let scrubbed = scrub("mail anna.k+test@example.org failed", &linux());
    assert_eq!(scrubbed, "mail <email> failed");
}

#[test]
fn names_of_two_characters_go_as_words_and_one_character_only_as_a_path_segment() {
    let short = values("/home/ab", "ab", &["cd"]);
    assert_eq!(
        scrub("ab-cd-error.log; abc, cdrom, tab", &short),
        "<user>-<host>-error.log; abc, cdrom, tab"
    );

    let single = values("/home/a", "a", &["c"]);
    assert_eq!(
        scrub(
            "a cat at /srv/a/report.txt and C:\\srv\\a\\x, /srv/ab/x",
            &single
        ),
        "a cat at /srv/<user>/report.txt and C:\\srv\\<user>\\x, /srv/ab/x"
    );
}

#[test]
fn a_placeholder_is_never_scrubbed_again() {
    let odd = values("/home/user", "user", &["host"]);
    assert_eq!(
        scrub("user on host, mail x@y.org", &odd),
        "<user> on <host>, mail <email>"
    );
}

#[test]
fn values_that_say_nothing_are_ignored() {
    let empty = ScrubValues {
        homes: vec!["/".to_owned(), String::new()],
        user: Some(String::new()),
        hosts: vec![" ".to_owned()],
    };
    let text = "a / b";
    assert_eq!(scrub(text, &empty), text);
}

#[test]
fn the_device_gives_its_own_values() {
    let device = ScrubValues::from_device();
    if let Some(home) = device.homes.first() {
        assert_eq!(scrub(&format!("{home}/x"), &device), "~/x");
    }
}
