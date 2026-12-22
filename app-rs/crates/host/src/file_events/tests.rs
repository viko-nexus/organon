use super::*;

async fn next(events: &mut mpsc::UnboundedReceiver<FsEvent>) -> (Kind, Option<bool>) {
    let event = tokio::time::timeout(Duration::from_secs(5), events.recv()).await;
    let event = event.expect("in time").expect("an event");
    (event.kind, event.is_directory)
}

#[tokio::test]
async fn one_file_is_followed_through_saves_deletes_and_folders() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt").to_string_lossy().into_owned();
    std::fs::write(&path, "0").unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    let _watch = Task(tokio::spawn(watch_file(path.clone(), move |event| {
        let _ = tx.send(event);
    })));
    // FSEvents may miss what happens just after a stream starts.
    let mut heard = false;
    for n in 0..25 {
        std::fs::write(&path, n.to_string()).unwrap();
        let wait = tokio::time::timeout(Duration::from_millis(200), events.recv()).await;
        if let Ok(Some(event)) = wait {
            assert_eq!(
                (event.kind, event.absolute_path.as_str()),
                (Kind::Update, path.as_str())
            );
            heard = true;
            break;
        }
    }
    assert!(heard, "the watch never started");
    tokio::time::sleep(SETTLE * 2).await;
    while events.try_recv().is_ok() {}

    let saved = dir.path().join(".a.txt.tmp");
    std::fs::write(&saved, "saved").unwrap();
    std::fs::rename(&saved, &path).unwrap();
    assert_eq!(next(&mut events).await, (Kind::Update, Some(false)));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(next(&mut events).await, (Kind::Delete, Some(false)));
    std::fs::write(&path, "back").unwrap();
    assert_eq!(next(&mut events).await, (Kind::Create, Some(false)));
    tokio::time::sleep(SETTLE * 2).await;
    while events.try_recv().is_ok() {}

    std::fs::remove_file(&path).unwrap();
    assert_eq!(next(&mut events).await, (Kind::Delete, Some(false)));
    std::fs::create_dir(&path).unwrap();
    assert_eq!(next(&mut events).await, (Kind::Create, Some(true)));
    tokio::time::sleep(POLL * 2).await;
    assert!(
        events.try_recv().is_err(),
        "a folder with no change says nothing"
    );
    std::fs::write(format!("{path}/inside"), "").unwrap();
    assert_eq!(next(&mut events).await, (Kind::Update, Some(true)));
}
