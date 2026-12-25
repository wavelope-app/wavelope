use super::*;

/// An mbox of `messages` (each its header section and text, lines ended with LF; written with
/// CRLF, as HEY's are), each after a `From ` line of `times`' (`Fri Feb 28 12:46:30 2025`).
fn mbox(messages: &[(&str, &str)]) -> Mbox {
    let mut file = String::new();
    for (time, message) in messages {
        file.push_str(&format!("From \"sender@example.com\" {time}\n"));
        file.push_str(&message.replace('\n', "\r\n"));
        file.push('\n');
    }
    Mbox::read(file.into_bytes()).unwrap()
}

fn mine() -> HashSet<String> {
    HashSet::from(["me@example.com".to_string()])
}

#[test]
fn an_mbox_is_split_at_from_lines_after_an_empty_line_and_given_back_as_it_came() {
    let file = "From \"a@example.com\" Fri Feb 28 12:46:30 2025\n\
                From: A <a@example.com>\r\nSubject: One\r\n\r\nFirst line\r\n\
                >From our experience, a line the mbox escaped\r\n\
                >>From a quote of one\r\n\
                From the middle of a paragraph, not a new message\r\n\
                \r\nLast\r\n\n\
                From someone@example.com Tue Mar  4 09:05:01 2025\n\
                From: B <b@example.com>\nSubject: Two\n\nIn LF\n\n";
    let mbox = Mbox::read(file.as_bytes().to_vec()).unwrap();
    assert_eq!(
        mbox.messages.len(),
        2,
        "a From in a paragraph isn't a new message"
    );
    let first = String::from_utf8(mbox.rfc5322(&mbox.messages[0])).unwrap();
    assert_eq!(
        first,
        "From: A <a@example.com>\r\nSubject: One\r\n\r\nFirst line\r\n\
         From our experience, a line the mbox escaped\r\n\
         >From a quote of one\r\n\
         From the middle of a paragraph, not a new message\r\n\r\nLast\r\n",
        "unescaped, the mbox's empty line after it left out"
    );
    let second = String::from_utf8(mbox.rfc5322(&mbox.messages[1])).unwrap();
    assert_eq!(
        second, "From: B <b@example.com>\r\nSubject: Two\r\n\r\nIn LF\r\n",
        "LF made CRLF"
    );
    assert_eq!(
        mbox.messages[0].received.unwrap().to_rfc3339(),
        "2025-02-28T12:46:30+00:00"
    );
    assert_eq!(
        mbox.messages[1].received.unwrap().to_rfc3339(),
        "2025-03-04T09:05:01+00:00",
        "a day of one digit, padded"
    );
    assert!(Mbox::read(b"Subject: not an mbox\r\n\r\n".to_vec()).is_err());
}

#[test]
fn a_message_is_read_for_what_decides_where_it_goes() {
    let mbox = mbox(&[(
        "Mon Dec  7 09:04:07 2026",
        "Delivered-To: Me@Example.com\n\
         X-Original-To: me+hey@example.com\n\
         From: =?UTF-8?B?SsOhbg==?= =?UTF-8?Q?_Nov=C3=A1k?=\n \
         <Jan@Example.SK>\n\
         To: Me <me@example.com>, \"Doe, Jane\" <jane@example.com>\n\
         Cc: undisclosed-recipients:;\n\
         Message-ID:\n <abc@example.sk>\n\
         Subject: =?iso-8859-2?Q?Va=B9a_objedn=E1vka?= 1234567890\n\
         List-Unsubscribe: <mailto:u@example.sk>\n\
         \n\
         Text\n",
    )]);
    let message = &mbox.messages[0];
    let from = message.from.as_ref().unwrap();
    assert_eq!(from.email, "jan@example.sk");
    assert_eq!(
        from.name, "Ján Novák",
        "its encoded words, a space between kept"
    );
    assert_eq!(message.recipients, ["me@example.com", "jane@example.com"]);
    assert_eq!(
        message.delivered_to,
        ["me@example.com", "me+hey@example.com"]
    );
    assert_eq!(message.message_id.as_deref(), Some("<abc@example.sk>"));
    assert_eq!(message.key(), Some(key(" <abc@example.sk>\r\n").as_str()));
    assert!(message.bulk);
    assert!(
        fold(&message.subject).ends_with("a objednavka 1234567890"),
        "Latin-2 read as Latin-1, š wrong and the rest as it should be: {:?}",
        message.subject
    );
}

#[test]
fn encoded_words_are_decoded_and_a_character_split_between_two_is_whole() {
    // "č" (C4 8D) split between two words.
    assert_eq!(decode_words("=?UTF-8?B?xA==?= =?UTF-8?B?jQ==?=ap"), "čap");
    assert_eq!(decode_words("=?utf-8?q?Hello=2C_world?="), "Hello, world");
    assert_eq!(
        decode_words("Re: =?UTF-8?Q?Pon=C3=BAka?= na tento týždeň"),
        "Re: Ponúka na tento týždeň",
        "text around them as it is"
    );
    assert_eq!(
        decode_words("=?UTF-8*sk?Q?=C5=BEiadne?="),
        "žiadne",
        "a language"
    );
    assert_eq!(decode_words("=?bogus"), "=?bogus", "not an encoded word");
    assert_eq!(decode_words("=?UTF-8?X?abc?="), "=?UTF-8?X?abc?=");
    assert_eq!(decode_words("50=?UTF-8?Q?=25?= off =QQ"), "50% off =QQ");
    assert_eq!(
        decode_words("=?a?q?b c?= =?UTF-8?Q?d?="),
        "=?a?q?b c?= d",
        "none with a space in it"
    );
    // One that never ends, over and over, takes no longer for it.
    let endless = "=?UTF-8?Q?a".repeat(200_000);
    assert_eq!(decode_words(&endless), endless);
}

#[test]
fn only_my_servers_own_delivery_says_an_address_is_mine() {
    let text = "Delivered-To: me@example.com\nX-Original-To: me+hey@example.com\n\
                Delivered-To: list@example.org\nX-Original-To: eve@example.net\n\
                From: Jana <jana@example.sk>\n\nHello.\n";
    let mbox = mbox(&[("Mon Dec  7 09:04:07 2026", text)]);
    assert_eq!(
        mbox.messages[0].delivered_to,
        ["me@example.com", "me+hey@example.com"]
    );
}

#[test]
fn the_header_ends_at_the_first_empty_line_however_lines_end() {
    let file = "From a@example.com Fri Feb 28 12:46:30 2025\nFrom: A <a@example.com>\n\
                Subject: One\n\nQuoted:\nSubject: Two\nList-Unsubscribe: <x>\r\n\r\nMore\n";
    let mbox = Mbox::read(file.as_bytes().to_vec()).unwrap();
    assert_eq!(mbox.messages[0].subject, "One");
    assert!(!mbox.messages[0].bulk, "that's in its text");
}

#[test]
fn a_date_is_read_where_the_from_line_has_no_time() {
    let file = "From MAILER-DAEMON\nDate: Tue, 04 Mar 2025 10:00:00 +0100 (CET)\n\nText\n";
    let mbox = Mbox::read(file.as_bytes().to_vec()).unwrap();
    assert_eq!(
        mbox.messages[0].received.unwrap().to_rfc3339(),
        "2025-03-04T09:00:00+00:00"
    );
}

/// A message from `from` to `to`, delivered to me unless it's mine, with `fields` more.
fn message(from: &str, to: &str, id: &str, subject: &str, fields: &str) -> String {
    let delivered = if from.contains("me@example.com") {
        String::new()
    } else {
        "Delivered-To: me@example.com\n".to_string()
    };
    format!(
        "{delivered}From: {from}\nTo: {to}\nMessage-ID: <{id}@example.com>\nSubject: {subject}\n\
         {fields}\nText\n"
    )
}

const A_YEAR_AGO: &str = "Mon Jan  6 10:00:00 2025";
const OLD: &str = "Mon Jan  5 10:00:00 2026";
const LATER: &str = "Mon Feb  2 10:00:00 2026";
const RECENT: &str = "Tue Nov 24 10:00:00 2026";
const NEWEST: &str = "Mon Dec  7 10:00:00 2026";
const BULK: &str = "List-Unsubscribe: <https://example.com/u>\n";

#[test]
fn each_message_goes_where_its_sender_says_and_mine_to_sent() {
    let mail = [
        // A friend I wrote to: approved, the archive.
        (
            OLD,
            message("Ann <ann@example.com>", "me@example.com", "1", "Lunch?", ""),
        ),
        (
            OLD,
            message(
                "me@example.com",
                "Ann <ann@example.com>",
                "2",
                "Re: Lunch?",
                "",
            ),
        ),
        // A newsletter: in the news, News's archive.
        (
            OLD,
            message(
                "Weekly <letter@example.com>",
                "me@example.com",
                "3",
                "Issue 1",
                BULK,
            ),
        ),
        (
            LATER,
            message(
                "Weekly <letter@example.com>",
                "me@example.com",
                "4",
                "Issue 2",
                BULK,
            ),
        ),
        // A shop's receipts, in bulk: screened in, the archive.
        (
            OLD,
            message(
                "shop@example.com",
                "me@example.com",
                "5",
                "Your order 123456",
                BULK,
            ),
        ),
        (
            LATER,
            message(
                "shop@example.com",
                "me@example.com",
                "6",
                "Payment received",
                BULK,
            ),
        ),
        // Someone who wrote once, long ago: screened in.
        (
            OLD,
            message("old@example.com", "me@example.com", "7", "Hello", ""),
        ),
        // Someone new in the last 30 days: still in the Screener, Sort through and unread.
        (
            RECENT,
            message("new@example.com", "me@example.com", "8", "Hi there", ""),
        ),
        (
            NEWEST,
            message("new@example.com", "me@example.com", "9", "Hi again", ""),
        ),
    ];
    let mail: Vec<(&str, &str)> = mail
        .iter()
        .map(|(time, text)| (*time, text.as_str()))
        .collect();
    let mbox = mbox(&mail);
    let plan = plan(&mbox, &mine(), &HashMap::new(), &HashSet::new());
    let places: Vec<(&str, Mailbox, bool)> = (plan.placed.iter())
        .map(|placed| {
            let subject = mbox.messages[placed.message].subject.as_str();
            (subject, placed.mailbox, placed.seen)
        })
        .collect();
    assert_eq!(
        places,
        [
            ("Lunch?", Mailbox::Archive, true),
            ("Re: Lunch?", Mailbox::Sent, true),
            ("Issue 1", Mailbox::NewsArchive, true),
            ("Issue 2", Mailbox::NewsArchive, true),
            ("Your order 123456", Mailbox::Archive, true),
            ("Payment received", Mailbox::Archive, true),
            ("Hello", Mailbox::Archive, true),
            ("Hi there", Mailbox::Inbox, false),
            ("Hi again", Mailbox::Inbox, false),
        ]
    );
    let kinds: Vec<(&str, Kind)> = (plan.senders.iter())
        .map(|(address, sender)| (address.as_str(), sender.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("ann@example.com", Kind::Approved),
            ("letter@example.com", Kind::News),
            ("new@example.com", Kind::New),
            ("old@example.com", Kind::Approved),
            ("shop@example.com", Kind::Approved),
        ],
        "me not among them"
    );
    assert_eq!(plan.new_senders(Kind::News), ["letter@example.com"]);
    assert_eq!(plan.count(Mailbox::Archive), 4);
    let new = &plan.senders["new@example.com"];
    assert_eq!(new.messages, [7, 8]);
    assert_eq!(new.first.unwrap().to_rfc3339(), "2026-11-24T10:00:00+00:00");
}

#[test]
fn mine_is_what_went_from_an_address_mail_came_to_and_wasnt_delivered() {
    let mail = [
        // Sent from an address of mine Wavelope doesn't know: one HEY delivered to.
        (
            OLD,
            "From: old-me@example.org\nTo: Bob <bob@example.com>\nMessage-ID: <1@example.com>\n\
             Subject: Hi Bob\n\nText\n"
                .to_string(),
        ),
        (
            OLD,
            "Delivered-To: old-me@example.org\nFrom: Bob <bob@example.com>\n\
             Message-ID: <2@example.com>\nSubject: Re: Hi Bob\n\nText\n"
                .to_string(),
        ),
        // To myself: mine sent, and the copy that came back is the same message.
        (
            LATER,
            message("me@example.com", "me@example.com", "3", "Note", ""),
        ),
        (
            LATER,
            "Delivered-To: me@example.com\nFrom: me@example.com\nMessage-ID: <3@example.com>\n\
             Subject: Note\n\nText\n"
                .to_string(),
        ),
        // Delivered to two of my addresses: one message.
        (
            A_YEAR_AGO,
            message("ann@example.com", "me@example.com", "4", "Twice", ""),
        ),
        (
            A_YEAR_AGO,
            message("ann@example.com", "me@example.com", "4", "Twice", ""),
        ),
    ];
    let mail: Vec<(&str, &str)> = mail
        .iter()
        .map(|(time, text)| (*time, text.as_str()))
        .collect();
    let mbox = mbox(&mail);
    // The copy that came back first: mine is the one imported all the same.
    let mut swapped = mbox.messages.clone();
    swapped.swap(2, 3);
    let swapped = Mbox {
        bytes: mbox.bytes.clone(),
        messages: swapped,
    };
    for mbox in [&mbox, &swapped] {
        let plan = plan(mbox, &mine(), &HashMap::new(), &HashSet::new());
        let places: Vec<(&str, Mailbox)> = (plan.placed.iter())
            .map(|placed| {
                (
                    mbox.messages[placed.message].subject.as_str(),
                    placed.mailbox,
                )
            })
            .collect();
        assert_eq!(
            places,
            [
                ("Hi Bob", Mailbox::Sent),
                ("Re: Hi Bob", Mailbox::Archive),
                ("Note", Mailbox::Sent),
                ("Twice", Mailbox::Archive),
            ]
        );
        assert_eq!(plan.again, 2);
        assert_eq!(
            plan.senders.keys().collect::<Vec<_>>(),
            ["ann@example.com", "bob@example.com"]
        );
        assert_eq!(
            plan.senders["bob@example.com"].kind,
            Kind::Approved,
            "I wrote to him"
        );
    }
}

#[test]
fn what_the_server_has_is_left_out_and_a_sender_known_here_stays_as_they_are() {
    let mail = [
        (
            OLD,
            message("on@example.com", "me@example.com", "1", "There already", ""),
        ),
        (
            OLD,
            message(
                "blocked@example.com",
                "me@example.com",
                "2",
                "Blocked one",
                "",
            ),
        ),
        (
            OLD,
            message("spammer@example.com", "me@example.com", "3", "Spam", ""),
        ),
        (
            OLD,
            message("reader@example.com", "me@example.com", "4", "News here", ""),
        ),
        (
            OLD,
            message(
                "friend@example.com",
                "me@example.com",
                "5",
                "Approved here",
                BULK,
            ),
        ),
        (
            RECENT,
            message("waiting@example.com", "me@example.com", "6", "New here", ""),
        ),
        (
            OLD,
            message(
                "waited@example.com",
                "me@example.com",
                "7",
                "Old, new here",
                BULK,
            ),
        ),
        (
            NEWEST,
            message("x@example.com", "me@example.com", "8", "Newest", ""),
        ),
    ];
    let mail: Vec<(&str, &str)> = mail
        .iter()
        .map(|(time, text)| (*time, text.as_str()))
        .collect();
    let mbox = mbox(&mail);
    let known = HashMap::from([
        (
            "blocked@example.com".to_string(),
            Known {
                blocked: true,
                ..Known::default()
            },
        ),
        (
            "spammer@example.com".to_string(),
            Known {
                spam: true,
                ..Known::default()
            },
        ),
        (
            "reader@example.com".to_string(),
            Known {
                approved: true,
                news: true,
                ..Known::default()
            },
        ),
        (
            "friend@example.com".to_string(),
            Known {
                approved: true,
                ..Known::default()
            },
        ),
        ("waiting@example.com".to_string(), Known::default()),
        ("waited@example.com".to_string(), Known::default()),
    ]);
    let on_server = HashSet::from([key("<1@example.com>")]);
    let plan = plan(&mbox, &mine(), &known, &on_server);
    let places: Vec<(&str, Mailbox, bool, Vec<String>)> = (plan.placed.iter())
        .map(|placed| {
            let subject = mbox.messages[placed.message].subject.as_str();
            (
                subject,
                placed.mailbox,
                placed.seen,
                placed.keywords.clone(),
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            (
                "Blocked one",
                Mailbox::Blocked,
                true,
                vec!["wavelope_blocked_from_archive".to_string()]
            ),
            (
                "Spam",
                Mailbox::Junk,
                true,
                vec!["wavelope_spam_from_archive".to_string()]
            ),
            ("News here", Mailbox::NewsArchive, true, vec![]),
            ("Approved here", Mailbox::Archive, true, vec![]),
            ("New here", Mailbox::Inbox, false, vec![]),
            ("Old, new here", Mailbox::Inbox, true, vec![],),
            ("Newest", Mailbox::Inbox, false, vec![]),
        ]
    );
    assert_eq!(plan.on_server, 1);
    assert!(plan.senders["on@example.com"].kind == Kind::Approved);
    assert!(plan.senders["friend@example.com"].known);
    assert_eq!(
        plan.new_senders(Kind::Approved),
        ["on@example.com"],
        "one the server has mail of is made here all the same"
    );
    assert_eq!(plan.new_senders(Kind::New), ["x@example.com"]);
}

fn read(time: &str, text: &str) -> Message {
    mbox(&[(time, text)]).messages.remove(0)
}

#[test]
fn a_newsletter_is_bulk_mail_that_isnt_mostly_notices() {
    let issue = |subject: &str, fields: &str| {
        read(
            OLD,
            &message("x@example.com", "me@example.com", "1", subject, fields),
        )
    };
    let news = |address: &str, messages: &[Message]| {
        is_news(address, &messages.iter().collect::<Vec<_>>())
    };
    let letters = [
        issue("Issue 12: Things", BULK),
        issue("Issue 13: More", BULK),
    ];
    assert!(news("letters@example.com", &letters));
    assert!(
        !news(
            "letters@example.com",
            &[issue("Issue 1", ""), issue("Issue 2", "")]
        ),
        "not in bulk: a person's"
    );
    assert!(
        news(
            "a@example.com",
            &[
                issue("Things", BULK),
                issue("More", BULK),
                issue("Less", "")
            ]
        ),
        "two thirds in bulk"
    );
    // Notices: by their subjects, a number of six digits, how they start, or their address.
    let notices = [
        issue("Potvrdenie rezervácie", BULK),
        issue("Vaša objednávka bola odoslaná", BULK),
        issue("Your receipt #1234-567890", BULK),
        issue("New sign in to your account", BULK),
    ];
    assert!(!news("shop@example.com", &notices));
    assert!(!news("x@example.com", &[issue("You've been pwned", BULK)]));
    assert!(!news(
        "x@example.com",
        &[issue("Re: Váš účet je pripravený", BULK)]
    ));
    assert!(
        news(
            "x@example.com",
            &[issue("Issue 13: Your developer story", BULK)]
        ),
        "not how it starts"
    );
    assert!(
        news(
            "noreply@mail.example.st",
            &[issue(
                "Hosting Weekly (11 September 2026)",
                &format!("{BULK}Auto-Submitted: auto-generated\n")
            )]
        ),
        "a newsletter can say a program sent it"
    );
    assert!(
        !news("hit-reply@example.com", &letters),
        "a network's messages"
    );
    assert!(!news("messages-noreply@example.com", &letters));
    for address in [
        "noreply@example.com",
        "no-reply@example.com",
        "do-not-reply@example.com",
    ] {
        assert!(news(address, &letters), "{address}: no reply isn't a reply");
    }
    assert!(!news("notifications@example.com", &letters));
    assert!(!news("x@notify.example.com", &letters));
    assert!(news(
        "x@example.com",
        &[
            issue("Sale!", BULK),
            issue("Your order 123", BULK),
            issue("New in", BULK)
        ]
    ));
    assert!(
        !news(
            "x@example.com",
            &[issue("Sale!", BULK), issue("Your order 123", BULK)]
        ),
        "half notices"
    );
    // Named a newsletter: news unless all of it is notices.
    for address in [
        "newsletter@mail.example.sk",
        "team@news.example.io",
        "someone@substack.com",
        "author@world.hey.com",
    ] {
        assert!(
            news(
                address,
                &[issue("Your order 1", BULK), issue("Spring", BULK)]
            ),
            "{address}"
        );
        assert!(!news(address, &[issue("Your order 1", BULK)]), "{address}");
    }
    assert!(news(
        "x@example.com",
        &[
            issue("The Example Newsletter: our newest posts", BULK),
            issue("Your account", BULK)
        ]
    ));
    assert!(!news("bordering@example.com", &[]), "no mail, no news");
    assert!(
        news("x@example.com", &[issue("Recorder of the border", BULK)]),
        "words, not parts of words"
    );
}
