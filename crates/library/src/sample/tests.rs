use super::*;

#[test]
fn between_them_two_chats_have_everything() {
    let (chat, other) = (lamp_room(), ferry_log());
    let all: Vec<_> = chat.messages.iter().chain(&other.messages).flat_map(Message::swipes).collect();
    let text = |needle: &str| all.iter().any(|swipe| swipe.text.contains(needle));
    for needle in [
        "\"",
        "“",
        "*",
        "**",
        "~~",
        "`",
        "```",
        "> ",
        "| ---",
        "---\n",
        "### ",
        "1. ",
        "- ",
        "https://",
        "<status>",
        "{{user}}",
        "😶",
        "שלום",
        "灯台",
        "?!",
        "###### ",
        "- [x] ",
        "      - ",
        ">   > ",
        "<div>",
        "](https://",
        "\t",
    ] {
        assert!(text(needle), "{needle}");
    }
    assert!(!text("@@"));
    assert!(all.iter().any(|swipe| swipe.reasoning().is_some()));
    assert!(all.iter().any(|swipe| swipe.cut_short()) && all.iter().any(|swipe| swipe.filtered()));
    assert!(chat.messages.iter().any(|message| message.hidden));
    assert!(chat.messages.iter().any(|message| message.yours && message.sender == Sender::NotRecorded));
    assert!(other.messages.iter().any(|message| message.yours && message.text().len() > 4_000));
    let last = chat.messages.last().unwrap();
    assert_eq!((last.swipes().len(), last.selected(), last.yours), (3, 0, false));
}

#[test]
fn a_long_chat_is_the_size_of_a_real_one() {
    let chat = long::watch(LONG, "", ORSOLYA, 600);
    assert_eq!(chat.messages.len(), 600);
    assert_eq!(chat, long::watch(LONG, "", ORSOLYA, 600), "the same every time");
    let mut sizes: Vec<_> = chat.messages.iter().filter(|m| !m.yours).map(|m| m.text().chars().count()).collect();
    sizes.sort_unstable();
    let middle = sizes[sizes.len() / 2];
    assert!((1500..2300).contains(&middle), "{middle}");
}

#[test]
fn it_opens_as_a_library() {
    let folder = tempfile::tempdir().unwrap();
    let library = write(&folder.path().join("sample"), false).unwrap();
    let chats = library.chats().unwrap();
    let list = chats.list().unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(chats.get(LAMP_ROOM).unwrap().unwrap(), lamp_room());
    assert_eq!(chats.get("no such chat").unwrap(), None);

    let files = library.character_files().unwrap();
    assert_eq!(
        files.iter().map(|f| (&*f.avatar, &*f.folder)).collect::<Vec<_>>(),
        [(MIRA, ""), (ORSOLYA, ""), (ARCHIVIST, "Small hours")]
    );
    let mira = library.character(MIRA).unwrap().unwrap();
    assert_eq!((mira.name(), mira.card.texts("alternate_greetings").count()), ("Mira Vale", 1));
    assert_eq!(mira.card.text("first_mes"), lamp_room().messages[0].text());

    let personas = library.personas().unwrap();
    assert_eq!(
        personas.iter().map(|p| (&*p.name, p.face.is_some())).collect::<Vec<_>>(),
        [("Nobody in particular", false), ("Sam", true), ("Wren", true)]
    );
    let settings = library.settings().unwrap();
    assert_eq!(settings.regex_scripts().len(), 2);
    assert!(library.background("harbour.png").is_some() && library.background("../settings.json").is_none());
}

#[test]
fn a_village_moves_in() {
    let folder = tempfile::tempdir().expect("a folder");
    let library = write(folder.path(), false).expect("a library");
    village(folder.path()).expect("more people");
    assert_eq!(library.character_files().expect("cards").len(), 12);
    let chats = library.chats().expect("a database").list().expect("chats");
    let fenna = chats.iter().find(|chat| chat.character == "Fenna Moor.png").expect("a chat with Fenna");
    assert_eq!((fenna.messages, fenna.title.as_str()), (84, "New chat"));
    assert!(fenna.reply.contains("The one behind it is."));
}
