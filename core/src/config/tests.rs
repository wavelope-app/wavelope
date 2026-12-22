//! My account in a file of mine: where it is, read, written around what's in it, and what it does
//! as the app starts. Every file is the test's own, never this Mac's.

use super::*;

fn fastmail() -> SyncAccount {
    SyncAccount::new("https://api.fastmail.com", "me@example.com")
}

#[test]
fn its_under_xdg_config_home_or_dot_config() {
    let home = Path::new("/Users/me");
    assert_eq!(
        path_in(None, home),
        Path::new("/Users/me/.config/waterway/config.toml")
    );
    assert_eq!(
        path_in(Some("/Users/me/dotfiles/config"), home),
        Path::new("/Users/me/dotfiles/config/waterway/config.toml")
    );
    // A relative path is ignored, as the XDG spec has it.
    assert_eq!(
        path_in(Some("dotfiles"), home),
        Path::new("/Users/me/.config/waterway/config.toml")
    );
}

#[test]
fn it_names_an_account_with_both_or_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    assert_eq!(read(&path).account, None, "no file");
    assert_eq!(read(&path).error, None);
    std::fs::write(
        &path,
        "# mine\n[account]\nserver = \"https://api.fastmail.com/\"\nusername = \" me@example.com \"\n",
    )
    .unwrap();
    assert_eq!(read(&path).account, Some(fastmail()), "as Settings has it");
    std::fs::write(&path, "[account]\nserver = \"https://api.fastmail.com\"\n").unwrap();
    assert_eq!(read(&path).account, None, "no username");
    std::fs::write(&path, "[account]\nserver = 1\nusername = \"me\"\n").unwrap();
    let file = read(&path);
    assert!(
        file.error
            .unwrap()
            .contains("account.server isn't a string")
    );
    std::fs::write(&path, "[account\n").unwrap();
    assert!(read(&path).error.unwrap().contains("isn't TOML"));
}

#[test]
fn its_written_around_whats_in_it_and_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    // A new one says what it is.
    let path = dir.path().join("waterway").join("config.toml");
    write(&path, &fastmail()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# Waterway's account"), "{text}");
    assert_eq!(read(&path).account, Some(fastmail()));

    // One of mine: its comments and the rest kept, the account changed in place.
    let mine = "# my dotfiles\n[account]\n# Fastmail\nserver = \"https://old.example.com\"\n\
                username = \"old@example.com\" # me\n\n[later]\nkept = true\n";
    std::fs::write(&path, mine).unwrap();
    write(&path, &fastmail()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        "# my dotfiles\n[account]\n# Fastmail\nserver = \"https://api.fastmail.com\"\n\
         username = \"me@example.com\" # me\n\n[later]\nkept = true\n"
    );

    // A link (a dotfiles checkout's): written through, still a link.
    let checkout = dir.path().join("dotfiles").join("config.toml");
    std::fs::create_dir_all(checkout.parent().unwrap()).unwrap();
    std::fs::write(
        &checkout,
        "[account]\nserver = \"https://old.example.com\"\n",
    )
    .unwrap();
    let link = dir.path().join("linked.toml");
    std::os::unix::fs::symlink(&checkout, &link).unwrap();
    write(&link, &fastmail()).unwrap();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(read(&checkout).account, Some(fastmail()));
    // Nothing left beside it.
    let left: Vec<_> = std::fs::read_dir(checkout.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["config.toml"]);

    // One that can't be read isn't written over.
    std::fs::write(&path, "[account\n").unwrap();
    assert!(write(&path, &fastmail()).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[account\n");
}

#[test]
fn as_it_starts_an_empty_database_takes_the_account_and_one_that_syncs_writes_its() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        "[account]\nserver = \"https://api.fastmail.com\"\nusername = \"me@example.com\"\n",
    )
    .unwrap();

    // Started over: empty, it syncs with the account the file names.
    let empty = Store::open_in_memory().unwrap();
    let said = on_start(&read(&path), &empty).unwrap();
    assert!(said.unwrap().contains("syncs with me@example.com"));
    assert_eq!(empty.sync_account().unwrap(), Some(fastmail()));

    // Mail of its own: kept, Connect asks before replacing it.
    let sample = Store::open_in_memory().unwrap();
    sample
        .insert_incoming(&crate::store::Incoming {
            mailbox: crate::store::Mailbox::Inbox,
            seen: false,
            from: crate::address::Address::new("Jana", "jana@example.sk"),
            reply_to: "",
            to: "me@example.com",
            cc: "",
            subject: "Hello",
            text: "Hi.",
            html: "",
            format: crate::rich::TextFormat::default(),
            remote_images: 0,
            received_at: chrono::Utc::now(),
            jmap_id: None,
            bcc: "",
            message_id: None,
            references: "",
            thread: None,
        })
        .unwrap();
    assert_eq!(on_start(&read(&path), &sample).unwrap(), None);
    assert_eq!(sample.sync_account().unwrap(), None);

    // Another account than the file's: nothing done here; Settings says so.
    let other = Store::open_in_memory().unwrap();
    other
        .set_sync_account(&SyncAccount::new(
            "https://api.fastmail.com",
            "other@example.com",
        ))
        .unwrap();
    assert_eq!(on_start(&read(&path), &other).unwrap(), None);

    // No file yet: the account it syncs with is written there.
    let fresh = dir.path().join("new").join("config.toml");
    let said = on_start(&read(&fresh), &other).unwrap();
    assert!(said.unwrap().contains("names other@example.com's account"));
    assert_eq!(read(&fresh).account.unwrap().username, "other@example.com");

    // An unreadable file: nothing taken from it, nothing written over it.
    std::fs::write(&path, "[account\n").unwrap();
    let empty = Store::open_in_memory().unwrap();
    assert_eq!(on_start(&read(&path), &empty).unwrap(), None);
    assert_eq!(empty.sync_account().unwrap(), None);
}
