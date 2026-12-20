//! Each app's library as it sits on disk: found from a folder above it, read
//! whole, songs and playlists in order.

use std::path::Path;

use kairo_switch::App;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn titles(library: &kairo_switch::Library) -> Vec<&str> {
    library
        .songs
        .iter()
        .map(|s| s.song.title.as_str())
        .collect()
}

#[test]
fn freeshow_shows_layouts_and_projects() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("FreeShow");
    let show = |id: &str, name: &str, category: &str| {
        format!(
            r#"["{id}",{{"name":"{name}","category":"{category}","settings":{{"activeLayout":"L"}},
            "meta":{{"title":"{name}","artist":"Ann","CCLI":"123","copyright":"© Ann"}},
            "slides":{{
              "a":{{"group":"Verse 1","children":["a2"],"items":[{{"lines":[{{"text":[{{"value":"Line "}},{{"value":"one"}}]}},{{"text":[{{"value":"Line two"}}]}}]}}]}},
              "a2":{{"group":null,"items":[{{"lines":[{{"text":[{{"value":"More"}}]}}]}}]}},
              "b":{{"group":"Chorus","items":[{{"lines":[{{"text":[{{"value":"Sing"}}]}}]}}]}}
            }},
            "layouts":{{"L":{{"name":"Default","slides":[{{"id":"b"}},{{"id":"a"}},{{"id":"b"}}]}}}},
            "media":{{}}}}]"#
        )
    };
    write(&root.join("Shows/Grace.show"), &show("s1", "Grace", "song"));
    write(
        &root.join("Shows/Notes.show"),
        r#"["s2",{"name":"Notes","category":"presentation","slides":{"x":{"group":"","items":[{"lines":[{"text":[{"value":"Welcome"}]}]}]}},"layouts":{},"settings":{},"meta":{}}]"#,
    );
    write(&root.join("Shows/Broken.show"), "not json");
    write(
        &root.join("Config/projects.json"),
        r#"{"projects":{"p":{"name":"Sunday","created":1,"shows":[{"id":"s1"},{"id":"img","type":"image"}]}},"folders":{}}"#,
    );

    let found = App::FreeShow
        .library_in(home.path())
        .expect("found from the folder above");
    let library = App::FreeShow.read(&found).unwrap();
    assert_eq!(titles(&library), ["Grace"]);
    let song = &library.songs[0].song;
    assert_eq!(song.artist, "Ann");
    assert_eq!(song.ccli_number.as_deref(), Some("123"));
    assert_eq!(
        song.text,
        "[Chorus]\nSing\n\n[Verse 1]\nLine one\nLine two\n\nMore\n\n[Chorus]\nSing"
    );
    assert_eq!(library.other_presentations, 1);
    assert_eq!(library.unreadable, 1);
    assert_eq!(library.playlists.len(), 1);
    assert_eq!(library.playlists[0].name, "Sunday");
    assert_eq!(library.playlists[0].songs, [library.songs[0].path.clone()]);
}

#[test]
fn openlp_database_with_authors_and_order() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("Data/songs/songs.sqlite");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch(
        "CREATE TABLE songs (id INTEGER PRIMARY KEY, title TEXT NOT NULL, alternate_title TEXT,
            lyrics TEXT NOT NULL, verse_order TEXT, copyright TEXT, ccli_number TEXT);
         CREATE TABLE authors (id INTEGER PRIMARY KEY, first_name TEXT, last_name TEXT, display_name TEXT NOT NULL);
         CREATE TABLE authors_songs (author_id INTEGER, song_id INTEGER, author_type TEXT DEFAULT '');
         INSERT INTO authors VALUES (1, 'John', 'Newton', 'John Newton');
         INSERT INTO authors_songs VALUES (1, 1, 'words');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO songs (id, title, lyrics, verse_order, copyright, ccli_number) VALUES (1, ?1, ?2, ?3, ?4, ?5)",
        [
            "Amazing Grace",
            "<?xml version='1.0' encoding='UTF-8'?>\n<song version=\"1.0\"><lyrics><verse type=\"v\" label=\"1\"><![CDATA[Amazing grace]]></verse><verse type=\"c\" label=\"1\"><![CDATA[Chorus words[---]Second]]></verse></lyrics></song>",
            "c1 v1 c1",
            "Public Domain",
            "22025",
        ],
    )
    .unwrap();
    drop(db);

    let found = App::OpenLp.library_in(home.path()).expect("found");
    let library = App::OpenLp.read(&found).unwrap();
    let song = &library.songs[0].song;
    assert_eq!(song.title, "Amazing Grace");
    assert_eq!(song.artist, "John Newton");
    assert_eq!(song.copyright.as_deref(), Some("Public Domain"));
    assert_eq!(
        song.text,
        "[Chorus]\nChorus words\n\nSecond\n\n[Verse 1]\nAmazing grace\n\n[Chorus]\nChorus words\n\nSecond"
    );
}

#[test]
fn opensong_files_in_folders_without_extensions() {
    let home = tempfile::tempdir().unwrap();
    write(
        &home.path().join("OpenSong/Songs/Hymns/Grace"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><song><title>Grace</title><author>Newton</author>\
         <lyrics>[V1]\n Amazing grace\n[C]\n Chorus</lyrics></song>",
    );
    write(&home.path().join("OpenSong/Songs/readme.txt"), "not a song");
    let found = App::OpenSong.library_in(home.path()).expect("found");
    let library = App::OpenSong.read(&found).unwrap();
    assert_eq!(titles(&library), ["Grace"]);
    assert_eq!(
        library.songs[0].song.text,
        "[Verse 1]\nAmazing grace\n\n[Chorus]\nChorus"
    );
    assert_eq!(
        library.unreadable, 0,
        "files that are not songs are not counted"
    );
}

#[test]
fn easyworship_databases_found_deep_in_a_profile() {
    let home = tempfile::tempdir().unwrap();
    let data = home
        .path()
        .join("Softouch/EasyWorship/Default/v6.1/Databases/Data");
    std::fs::create_dir_all(&data).unwrap();
    let songs = rusqlite::Connection::open(data.join("Songs.db")).unwrap();
    songs
        .execute_batch(
            "CREATE TABLE song (title TEXT, author TEXT, copyright TEXT,
                                reference_number TEXT, vendor_id INTEGER);
             INSERT INTO song VALUES ('Grace', 'Newton', 'Public Domain', '22025', 1);",
        )
        .unwrap();
    let words = rusqlite::Connection::open(data.join("SongWords.db")).unwrap();
    words
        .execute_batch(
            "CREATE TABLE word (song_id INTEGER, words TEXT);
             INSERT INTO word VALUES (1, '{\\rtf1\\ansi{\\fonttbl{\\f0 Tahoma;}}\\f0 Verse 1\\par Amazing grace\\par\\par Chorus\\par Sing}');",
        )
        .unwrap();
    drop((songs, words));
    // A newer backup in Archive is not the library.
    let archive = home
        .path()
        .join("Softouch/EasyWorship/Default/v6.1/Databases/Archive");
    std::fs::create_dir_all(&archive).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    for name in ["Songs.db", "SongWords.db"] {
        std::fs::copy(data.join(name), archive.join(name)).unwrap();
    }
    let found = App::EasyWorship.library_in(home.path()).expect("found");
    assert_eq!(found, data);
    let library = App::EasyWorship.read(&found).unwrap();
    let song = &library.songs[0].song;
    assert_eq!(song.title, "Grace");
    assert_eq!(song.ccli_number.as_deref(), Some("22025"));
    assert_eq!(song.text, "[Verse 1]\nAmazing grace\n\n[Chorus]\nSing");
}

#[test]
fn nothing_is_found_where_there_is_no_library() {
    let empty = tempfile::tempdir().unwrap();
    for app in App::ALL {
        assert!(app.library_in(empty.path()).is_none(), "{}", app.name());
    }
}
