use super::*;
use kairo_domain::overlay::{OverlayBackgroundType, OverlayElementKind};
use serde_json::json;

fn rtf(words: &str) -> Value {
    json!(format!("{{\\rtf1 {words}}}").into_bytes())
}

fn white() -> Value {
    json!({"red": 1.0, "green": 1.0, "blue": 1.0, "alpha": 1.0})
}

/// One slide element: `bounds` is x, y, width, height.
fn part(name: &str, info: u64, shape: u64, bounds: [f64; 4], fill: Value) -> Value {
    json!({"info": info, "element": {
        "name": name, "hidden": false, "opacity": 1.0, "rotation": 0.0, "flipMode": 0,
        "bounds": {"origin": {"x": bounds[0], "y": bounds[1]},
                   "size": {"width": bounds[2], "height": bounds[3]}},
        "fill": {"enable": fill.is_object(), "FillType": fill},
        "stroke": {"enable": false},
        "path": {"closed": true, "shape": {"type": shape}, "points": [
            {"curved": false, "point": {"x": 0.0, "y": 0.0}},
            {"curved": false, "point": {"x": 1.0, "y": 0.0}},
            {"curved": false, "point": {"x": 1.0, "y": 1.0}}]},
        "text": {"rtf_data": if info & 2 != 0 { rtf("Sample") } else { json!([]) },
            "vertical_alignment": 2, "scale_behavior": 0,
            "attributes": {"capitalization": 1, "kerning": 3.0,
                "font": {"name": "HelveticaNeue-Bold", "size": 60.0},
                "fill": {"__tag": "text_solid_fill", "text_solid_fill": white()},
                "paragraph_style": {"alignment": 1, "line_height_multiple": 1.0}}}}})
}

fn solid() -> Value {
    json!({"__tag": "color", "color": {"red": 1.0, "green": 0.0, "blue": 0.0, "alpha": 0.5}})
}

fn slide(elements: Vec<Value>) -> Value {
    json!({"uuid": "AB", "size": {"width": 1920.0, "height": 1080.0},
           "draws_background_color": false, "elements": elements})
}

fn song_root() -> Value {
    let cue = |words: &str| {
        let mut text = part("Text", 3, 1, [100.0, 100.0, 1000.0, 500.0], Value::Null);
        text["element"]["text"]["rtf_data"] = rtf(words);
        json!({"actions": [{"ActionTypeData": {"slide": {"Slide": {"presentation":
            {"base_slide": slide(vec![text])}}}}}]})
    };
    let group = |id: &str, name: &str, cue: &str| {
        json!({"meta": {"uuid": id, "Kind": {"group": {"name": name}}},
               "children": [{"meta": {"uuid": cue}}]})
    };
    json!({"name": "Grace", "selected_arrangement": "A",
        "cue_group_placements": [group("G1", "Verse 1", "C1"), group("G2", "Chorus", "C2")],
        "cues": {"C1": cue("first"), "C2": cue("second")},
        "arrangements": [{"uuid": "A", "group_identifiers_v2": ["G1", "G2", "G1"]}],
        "ccli": {"author": "Someone", "song_number": 42, "copyright_year": 1990,
                 "publisher": "A Press", "song_title": "Grace"}})
}

fn doc(kind: &str, path: &str, root: Value) -> Document {
    Document {
        kind: kind.into(),
        path: path.into(),
        root,
    }
}

#[test]
fn a_song_follows_its_arrangement_and_other_slides_stay_behind() {
    let mut bible = song_root();
    bible["bible_reference"] = json!({"book_name": "John"});
    let mut notices = song_root();
    notices["ccli"] = json!({});
    notices["cue_group_placements"][0]["meta"]["Kind"]["group"]["name"] = json!("Slides");
    notices["cue_group_placements"][1]["meta"]["Kind"]["group"]["name"] = json!("");
    let playlist = json!({"playlists": [{"meta": {"name": "PLAYLIST"}, "children": [
        {"meta": {"name": "Sunday"}, "children": [
            {"meta": {"Kind": {"item": {"ItemType": {"presentation": {"document_path":
                {"RelativeFilePath": {"local": {"path": "Libraries/Songs/Grace.pro"}}}}}}}}},
            {"meta": {"Kind": {"item": {"ItemType": {"presentation": {"document_path":
                {"RelativeFilePath": {"local": {"path": "Libraries/Songs/News.pro"}}}}}}}}}]}]}]});
    let library = assemble(
        &[
            doc("PlaylistLibrary", "", playlist),
            doc("Presentation", "Songs/Grace", song_root()),
            doc("Presentation", "Songs/John", bible),
            doc("Presentation", "Songs/News", notices),
        ],
        &Assets::default(),
    );
    assert_eq!(library.songs.len(), 1);
    assert_eq!(library.other_presentations, 2);
    let song = &library.songs[0].song;
    assert_eq!(song.ccli_number.as_deref(), Some("42"));
    let order: Vec<_> = song.text.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(
        order.iter().filter(|l| **l == "first").count(),
        2,
        "{order:?}"
    );
    assert_eq!(
        library.playlists,
        [SongPlaylist {
            name: "Sunday".into(),
            songs: vec!["Songs/Grace".into()]
        }]
    );
    assert!(library.lyrics_look.is_some() && library.scripture_look.is_some());
}

#[test]
fn a_scripture_slide_keeps_its_type_boxes_and_shapes() {
    let mut turned = part("Corner", 1, 8, [1820.0, -100.0, 200.0, 200.0], solid());
    turned["element"]["rotation"] = json!(90.0);
    let root = json!({"slides": [
        {"name": "Title", "base_slide": slide(vec![
            part("Title", 3, 1, [0.0, 0.0, 900.0, 200.0], Value::Null)])},
        {"name": "Scripture", "base_slide": slide(vec![
            turned,
            part("Reference", 3, 1, [192.0, 108.0, 960.0, 108.0], Value::Null),
            part("Verse", 3, 1, [-10.0, 540.0, 1940.0, 324.0], Value::Null),
            part("Band", 1, 1, [0.0, 540.0, 2000.0, 324.0], solid()),
            part("Background", 1, 1, [0.0, 0.0, 1920.0, 1080.0], solid())])}]});
    let themes = design::themes(&doc("Theme", "Black/Theme", root), &Assets::default());
    assert_eq!(themes.len(), 1, "titles have no place in Kairo");
    let found = &themes[0];
    assert_eq!(
        (found.name.as_str(), found.id.as_str(), found.kind),
        ("Black: Scripture", "pp-ab", OverlayContentKind::Scripture)
    );
    let theme = &found.theme;
    assert_eq!(theme.background.kind, OverlayBackgroundType::Color);
    assert_eq!(theme.background.color, "#ff0000");
    assert_eq!(theme.background.opacity, 0.5);
    assert_eq!(theme.verse.font_family, "'Helvetica Neue', sans-serif");
    assert_eq!(
        (theme.verse.font_size_px, theme.verse.font_weight),
        (60.0, 700.0)
    );
    let frame = &theme.verse.frame;
    assert_eq!(
        (frame.x_pct, frame.width_pct, frame.y_pct),
        (0.0, 100.0, 50.0)
    );
    assert!(theme.reference.show);
    assert!((theme.reference.text.frame.x_pct - 10.0).abs() < 1e-9);
    let [band, corner] = &theme.elements[..] else {
        panic!("{:?}", theme.elements)
    };
    assert_eq!(
        (band.kind, band.above_text),
        (OverlayElementKind::Rectangle, false)
    );
    assert_eq!(band.frame.width_pct, 100.0);
    // Half of the corner is off the frame: the box stops at the edge.
    assert_eq!(
        (corner.kind, corner.above_text),
        (OverlayElementKind::Path, true)
    );
    assert_eq!(corner.frame.y_pct, 0.0);
    assert!((corner.frame.x_pct + corner.frame.width_pct - 100.0).abs() < 1e-9);
    assert!(corner.path_closed());
}

#[test]
fn words_get_the_room_kairo_would_cut_them_off_without() {
    let plate = || part("Plate", 1, 8, [100.0, 990.0, 100.0, 40.0], solid());
    let root = json!({"slides": [
        {"name": "Lyrics", "base_slide": slide(vec![
            part("Text", 3, 1, [100.0, 500.0, 1700.0, 80.0], Value::Null)])},
        {"name": "Scripture", "base_slide": slide(vec![
            part("Reference", 3, 1, [1000.0, 990.0, 100.0, 40.0], solid()),
            plate(),
            part("Verse", 3, 1, [100.0, 100.0, 1700.0, 950.0], Value::Null)])}]});
    let themes = design::themes(&doc("Theme", "Tight/Theme", root), &Assets::default());
    let lyrics = &themes[0].theme;
    assert_eq!(lyrics.layout.padding_px, 0.0);
    // Four lines of 72 px, ending where the words did: they stand at the bottom.
    let frame = &lyrics.verse.frame;
    assert!((frame.height_pct - 288.0 / 10.8).abs() < 1e-6, "{frame:?}");
    assert!((frame.y_pct + frame.height_pct - 580.0 / 10.8).abs() < 1e-6);
    assert!(!lyrics.layout.auto_fit_text);

    let scripture = &themes[1].theme;
    let (verse, reference) = (&scripture.verse.frame, &scripture.reference.text.frame);
    assert!(reference.width_pct > 40.0, "{reference:?}");
    assert!(verse.y_pct + verse.height_pct <= reference.y_pct + 1e-6);
    assert!(scripture.layout.auto_fit_text);
    // A plate between the two does not cover the reference.
    assert!(scripture.elements.iter().all(|e| !e.above_text));
    assert!(scripture.elements.iter().any(|e| e.frame == *reference));
}

#[test]
fn a_timer_joins_its_name_and_length() {
    let names = json!({"timers": [{"uuid": "A", "name": "Break"}, {"uuid": "B", "name": "Start"},
                                  {"uuid": "C", "name": "No length"}]});
    let lengths = json!({"timers": [
        {"uuid": "B", "configuration": {"allows_overrun": true, "TimerType":
            {"countdown_to_time": {"period": 1, "time_of_day": 18000.0}}}},
        {"uuid": "A", "configuration": {"TimerType": {"countdown": {"duration": 300.0}}}}]});
    let found = timers([&names, &lengths].into_iter());
    let seen: Vec<_> = found
        .iter()
        .map(|t| (t.name.as_str(), &t.length, t.overrun))
        .collect();
    assert_eq!(
        seen,
        [
            ("Break", &TimerLength::Seconds(300.0), false),
            ("Start", &TimerLength::Until("17:00".into()), true),
        ]
    );
}

#[test]
fn media_stays_inside_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.png"), b"x").unwrap();
    let reference = |id: &str, path: &str| {
        json!({"asset_id": id, "source": {"File": {"local_url":
            {"relative_file_path": {"Local": {"path": path}}}}}})
    };
    let cache = json!({"documents": {"d": {"projection": {"references": [
        reference("IN", "a.png"), reference("GONE", "b.png"), reference("OUT", "../a.png")]}}}});
    let assets = Assets::from_cache(&cache, dir.path());
    assert!(assets.file(&json!({"asset_id": "in"})).is_some());
    assert!(assets.file(&json!({"asset_id": "gone"})).is_none());
    assert!(!assets.0.contains_key("out"));
}

#[test]
fn a_damaged_document_is_counted_and_the_rest_is_read() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("DocumentStore")).unwrap();
    let db = Connection::open(dir.path().join(DATABASE)).unwrap();
    db.execute_batch("CREATE TABLE workspace_streams (kind, core_path, scope, snapshot)")
        .unwrap();
    let good = loro::LoroDoc::new();
    good.get_map("root").insert("name", "Empty").unwrap();
    let good = good.export(loro::ExportMode::Snapshot).unwrap();
    for (path, bytes) in [("bad", b"nonsense".to_vec()), ("good", good)] {
        db.execute(
            "INSERT INTO workspace_streams VALUES ('Presentation', ?1, 0, ?2)",
            rusqlite::params![path, bytes],
        )
        .unwrap();
    }
    drop(db);
    let library = read(dir.path()).unwrap();
    assert_eq!((library.unreadable, library.other_presentations), (1, 1));
}

#[test]
fn short_section_names_mark_a_song() {
    for name in ["Verse 1", "Pre-Chorus", "V1", "v 2", "C", "Ch1"] {
        assert!(sounds_sung(name), "{name}");
    }
    for name in ["", "1", "Slides", "Vision", "Cafe", "Welcome", "CV"] {
        assert!(!sounds_sung(name), "{name}");
    }
}

/// Protobuf, as the files of ProPresenter 7 to 21 hold it.
fn field(number: u32, payload: impl AsRef<[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    for mut n in [(number << 3 | 2) as usize, payload.as_ref().len()] {
        while n > 127 {
            out.push((n & 127) as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }
    out.extend_from_slice(payload.as_ref());
    out
}

fn whole(number: u8, value: u8) -> Vec<u8> {
    vec![number << 3, value]
}

fn real(number: u8, value: f64) -> Vec<u8> {
    [&[number << 3 | 1][..], &value.to_le_bytes()].concat()
}

fn id(number: u32, id: &str) -> Vec<u8> {
    field(number, field(1, id))
}

/// A `.pro` file: a verse and a chorus, sung chorus first.
fn pro(name: &str, groups: [&str; 2]) -> Vec<u8> {
    let cue = |cue: &str, words: &str| {
        let text = field(13, field(5, format!("{{\\rtf1 {words}}}")));
        let bounds = field(3, field(2, [real(1, 900.0), real(2, 300.0)].concat()));
        let element = field(1, field(1, [field(2, "Text"), bounds, text].concat()));
        let size = field(6, [real(1, 1920.0), real(2, 1080.0)].concat());
        let slide = field(23, field(2, field(1, [element, size].concat())));
        field(13, [id(1, cue), field(10, slide)].concat())
    };
    let group = |group: &str, name: &str, cue: &str| {
        let about = field(1, [id(1, group), field(2, name)].concat());
        field(12, [about, id(2, cue)].concat())
    };
    [
        field(3, name),
        id(10, "ARR"),
        field(11, [id(1, "ARR"), id(3, "G2"), id(3, "G1")].concat()),
        group("G1", groups[0], "C1"),
        group("G2", groups[1], "C2"),
        cue("C2", "sing"),
        cue("C1", "first"),
        // Empty, as ordinary presentations can have it.
        field(15, ""),
    ]
    .concat()
}

fn save(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn the_files_of_versions_before_22_are_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("ProPresenter");
    let songs = home.join("Libraries/Songs");
    save(
        &songs.join("Grâce.pro"),
        &pro("Grâce", ["Verse 1", "Chorus"]),
    );
    save(&songs.join("News.pro"), &pro("News", ["", "Slides"]));
    save(&songs.join("Empty.pro"), b"");
    save(&home.join("Media/Assets/sky.png"), b"x");
    save(&home.join("Themes/Black/Assets/back.jpg"), b"x");

    // Another computer's folder, and only its full address.
    let moved = "file:///Users/gone/ProPresenter/Libraries/Songs/Gr%C3%A2ce.pro";
    let local = |root: u8, path: &str| field(4, [whole(1, root), field(2, path)].concat());
    let song = |url: Vec<u8>| field(4, field(1, url));
    let items = [
        field(1, song(field(1, moved))),
        // Linked to a Planning Center item, saved on Windows.
        field(
            1,
            field(6, field(2, song(local(10, "Libraries\\Songs\\Grâce.pro")))),
        ),
        field(1, song(local(10, "Libraries/Songs/Gone.pro"))),
    ]
    .concat();
    let lists = |kind: u8, items: Vec<u8>| {
        let list = field(1, [field(2, "Sunday"), field(13, items)].concat());
        let root = [field(2, "PLAYLIST"), field(12, list)].concat();
        [whole(2, kind), field(3, root)].concat()
    };
    save(&home.join("Playlists/Library"), &lists(1, items));
    let media = field(5, field(2, local(10, "Media/Assets/sky.png")));
    let cue = field(5, field(10, [field(20, media)].concat()));
    save(&home.join("Playlists/Media"), &lists(2, field(1, cue)));

    let picture = field(2, local(12, "Assets/back.jpg"));
    let fill = field(9, [field(3, picture), whole(4, 1)].concat());
    let shape = field(8, field(3, whole(1, 1)));
    let bounds = |w: f64, h: f64| field(3, field(2, [real(1, w), real(2, h)].concat()));
    let back = field(
        1,
        [bounds(1920.0, 1080.0), fill, shape, real(5, 1.0)].concat(),
    );
    let words = field(1, [field(2, "Lyrics"), bounds(1800.0, 500.0)].concat());
    let slide = [
        field(1, [words, whole(4, 3)].concat()),
        field(1, [back, whole(4, 1)].concat()),
        field(6, [real(1, 1920.0), real(2, 1080.0)].concat()),
        id(7, "AB"),
    ]
    .concat();
    let theme = field(3, [field(1, slide), field(2, "Lyrics")].concat());
    save(&home.join("Themes/Black/Theme"), &theme);

    let timer = |name: &str, length: Vec<u8>| {
        field(3, [id(1, name), field(2, name), field(10, length)].concat())
    };
    let to_time = [real(1, 18000.0), whole(2, 1)].concat();
    let timers = [
        timer("Break", [field(1, real(1, 300.0)), whole(4, 1)].concat()),
        timer("Start", field(2, to_time)),
    ]
    .concat();
    save(&home.join("Configuration/Timers"), &timers);
    let message = |text: &str| field(2, [id(1, "M"), field(10, text)].concat());
    let messages = [message("${AB-1}"), message("Starts in ${AB-1}")].concat();
    save(&home.join("Configuration/Messages"), &messages);

    for picked in [dir.path(), &home, &home.join("Libraries"), &songs] {
        assert_eq!(workspace_in(picked).as_ref(), Some(&home), "{picked:?}");
    }
    let library = read(&home).unwrap();
    assert_eq!((library.unreadable, library.other_presentations), (1, 1));
    let [song] = &library.songs[..] else {
        panic!("{:?}", library.songs)
    };
    assert_eq!(song.song.title, "Grâce");
    assert_eq!(song.song.text, "[Chorus]\nsing\n\n[Verse 1]\nfirst");
    assert_eq!(library.playlists.len(), 1);
    assert_eq!(library.playlists[0].name, "Sunday");
    assert_eq!(library.playlists[0].songs, [&*song.path, &*song.path]);
    assert_eq!(library.media.len(), 1);
    assert!(library.media[0].files[0].ends_with("Media/Assets/sky.png"));
    assert!(library.lyrics_look.is_some());
    let theme = &library.themes[0];
    assert_eq!(
        (theme.name.as_str(), theme.id.as_str()),
        ("Black: Lyrics", "pp-ab")
    );
    assert_eq!(theme.theme.background.kind, OverlayBackgroundType::Image);
    let timers: Vec<_> = library.timers.iter().map(|t| &t.length).collect();
    assert_eq!(
        timers,
        [
            &TimerLength::Seconds(300.0),
            &TimerLength::Until("17:00".into())
        ]
    );
    assert!(library.timers[0].overrun);
    let messages: Vec<_> = library.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(messages, ["Starts in"]);
}

#[test]
fn an_upgraded_workspace_wins_over_its_old_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("old/Libraries")).unwrap();
    assert_eq!(workspace_in(dir.path()), Some(dir.path().join("old")));
    save(&dir.path().join("new").join(DATABASE), b"");
    assert_eq!(workspace_in(dir.path()), Some(dir.path().join("new")));
    assert_eq!(workspace_in(&dir.path().join("none")), None);
}

/// Prints what this computer's own library holds, or the one in the folder
/// `PROPRESENTER_LIBRARY` names.
#[test]
#[ignore = "needs ProPresenter on this computer"]
fn this_computers_library() {
    let folder = std::env::var_os("PROPRESENTER_LIBRARY").map(PathBuf::from);
    let workspace = folder.map_or_else(find_workspace, |f| workspace_in(&f));
    let library = read(&workspace.unwrap()).unwrap();
    for s in &library.songs {
        println!(
            "song {} {:?}\n{}\n",
            s.path, s.song.ccli_number, s.song.text
        );
    }
    for t in library
        .themes
        .iter()
        .chain(&library.lyrics_look)
        .chain(&library.scripture_look)
    {
        println!(
            "theme {:?} {} {} bg={:?} elements={} ref={} font={} {}",
            t.kind,
            t.id,
            t.name,
            t.theme.background.kind,
            t.theme.elements.len(),
            t.theme.reference.show,
            t.theme.verse.font_family,
            t.theme.verse.font_size_px
        );
    }
    println!("{:#?}\n{:#?}", library.playlists, library.media);
    println!("{:#?}\n{:#?}", library.timers, library.messages);
    println!(
        "others {} unreadable {}",
        library.other_presentations, library.unreadable
    );
}
