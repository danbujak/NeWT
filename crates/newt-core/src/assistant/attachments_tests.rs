use std::path::PathBuf;

use super::attachments::{AttachmentError, FileKind, MAX_FILE_BYTES, file_infos, read_files};

fn write(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn each_kind_is_read_whole_under_its_own_name() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [
        write(&dir, "made-up.pdf", b"%PDF-1.7 made up"),
        write(&dir, "made-up.PNG", b"\x89PNG made up"),
        write(&dir, "made-up.jpg", &[0xff, 0xd8, 0xff, 0xe0, 1]),
        write(&dir, "made-up.jpeg", &[0xff, 0xd8, 0xff, 0xe1, 2]),
        write(&dir, "made-up.csv", b"name,amount\nExample,100.00\n"),
    ];
    let files = read_files(&paths).unwrap();
    let kinds: Vec<_> = files.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [
            FileKind::Pdf,
            FileKind::Png,
            FileKind::Jpeg,
            FileKind::Jpeg,
            FileKind::Text
        ]
    );
    assert_eq!(files[0].name, "made-up.pdf");
    assert_eq!(files[4].bytes, b"name,amount\nExample,100.00\n");
    let text = write(&dir, "made-up.txt", b"Balance 100.00");
    assert_eq!(read_files(&[text]).unwrap()[0].kind, FileKind::Text);
}

#[test]
fn sizes_are_given_in_words() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [
        write(&dir, "a.txt", &[b'a'; 999]),
        write(&dir, "b.txt", &[b'a'; 1_500]),
        write(&dir, "c.txt", &vec![b'a'; 1_250_000]),
    ];
    let sizes: Vec<_> = file_infos(&paths)
        .unwrap()
        .into_iter()
        .map(|f| f.size)
        .collect();
    assert_eq!(sizes, ["999 bytes", "2 KB", "1.3 MB"]);
}

#[test]
fn a_message_takes_five_files() {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..6)
        .map(|i| write(&dir, &format!("{i}.txt"), b"made up"))
        .collect();
    assert_eq!(file_infos(&paths[..5]).unwrap().len(), 5);
    assert_eq!(file_infos(&paths), Err(AttachmentError::TooMany));
    assert_eq!(read_files(&paths), Err(AttachmentError::TooMany));
}

#[test]
fn the_files_of_a_message_hold_ten_megabytes_together() {
    let dir = tempfile::tempdir().unwrap();
    let most = write(&dir, "most.txt", &vec![b'a'; MAX_FILE_BYTES as usize - 4]);
    let last = write(&dir, "last.txt", b"abcd");
    let over = write(&dir, "over.txt", b"abcde");
    assert_eq!(read_files(&[&most, &last]).unwrap().len(), 2);
    assert_eq!(file_infos(&[&most, &over]), Err(AttachmentError::TooLarge));
    assert_eq!(read_files(&[&most, &over]), Err(AttachmentError::TooLarge));
}

#[test]
fn a_file_that_cannot_be_sent_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let kind = write(&dir, "sheet.xlsx", b"made up");
    assert_eq!(
        file_infos(&[kind]).unwrap_err().to_string(),
        "sheet.xlsx isn't a PDF, CSV, text, PNG or JPEG file."
    );
    let empty = write(&dir, "empty.csv", b"");
    assert_eq!(
        file_infos(&[empty]).unwrap_err().to_string(),
        "empty.csv is empty."
    );
    let missing = dir.path().join("gone.pdf");
    assert_eq!(
        read_files(&[missing]).unwrap_err().to_string(),
        "Couldn't read gone.pdf."
    );
    let folder = dir.path().join("folder.txt");
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(
        file_infos(&[folder]).unwrap_err().to_string(),
        "Couldn't read folder.txt."
    );
    for (name, bytes, kind) in [
        ("fake.pdf", &b"hello"[..], "PDF"),
        ("fake.png", b"hello", "PNG"),
        ("fake.jpg", b"hello", "JPEG"),
        ("wide.csv", b"a\0,\0", "plain text"),
    ] {
        let path = write(&dir, name, bytes);
        assert_eq!(
            read_files(&[path]).unwrap_err().to_string(),
            format!("{name} isn't really a {kind} file.")
        );
    }
}

#[test]
fn debug_shows_neither_the_name_nor_what_the_file_holds() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "secret-name.txt", b"secret words");
    let shown = format!("{:?}", read_files(&[path]).unwrap());
    assert_eq!(shown, "[Attachment(Text, 12 bytes)]");
}

#[test]
fn text_that_is_not_utf8_is_read_as_latin_1() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "made-up.csv", b"Caf\xe9,1.00");
    assert_eq!(
        read_files(&[path]).unwrap()[0].bytes,
        "Café,1.00".as_bytes()
    );
}
