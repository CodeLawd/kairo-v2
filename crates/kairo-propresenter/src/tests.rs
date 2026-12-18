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

/// Prints what this computer's own library holds.
#[test]
#[ignore = "needs ProPresenter on this computer"]
fn this_computers_library() {
    let library = read(&find_workspace().unwrap()).unwrap();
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
