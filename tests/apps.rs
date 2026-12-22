use nuchdesk::platform::windows::apps::best_shortcut;
use std::path::PathBuf;

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

#[test]
fn shortcut_exact_beats_prefix_beats_contains() {
    let c = paths(&[
        r"C:\SM\Programs\Microsoft Excel Viewer.lnk",
        r"C:\SM\Programs\Office\Excel Tools.lnk",
        r"C:\SM\Programs\Excel.lnk",
    ]);
    assert_eq!(best_shortcut("excel", &c), Some(PathBuf::from(r"C:\SM\Programs\Excel.lnk")));
    let c = paths(&[r"C:\SM\Microsoft Excel Viewer.lnk", r"C:\SM\Excel Tools.lnk"]);
    assert_eq!(best_shortcut("EXCEL", &c), Some(PathBuf::from(r"C:\SM\Excel Tools.lnk")));
    let c = paths(&[r"C:\SM\Microsoft Excel Viewer.lnk"]);
    assert_eq!(best_shortcut("excel", &c), Some(PathBuf::from(r"C:\SM\Microsoft Excel Viewer.lnk")));
}

#[test]
fn shortcut_ties_prefer_shortest_path() {
    let c = paths(&[r"C:\SM\Programs\Deep\Folder\Paint.lnk", r"C:\SM\Paint.lnk"]);
    assert_eq!(best_shortcut("paint", &c), Some(PathBuf::from(r"C:\SM\Paint.lnk")));
}

#[test]
fn shortcut_none_when_no_match() {
    assert_eq!(best_shortcut("photoshop", &paths(&[r"C:\SM\Paint.lnk"])), None);
}
