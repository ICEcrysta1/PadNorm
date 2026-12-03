use super::*;

#[test]
fn file_diagnostics_keep_read_context_and_cleanup_errors() {
    let path = Path::new("config/settings.yaml");
    let operation = FileError::Read {
        path: path.to_owned(),
        source: PathError::Link(path.to_owned()).into(),
    }
    .into();
    let expected = message::message_context(path, &message::err_path_link(&path.display()));
    assert_eq!(to_text(&operation), expected);
    assert_eq!(operation.kind(), io::ErrorKind::InvalidData);

    let cleanup = FileError::Cleanup {
        operation,
        cleanup: FileError::Changed.into(),
    }
    .into();
    assert_eq!(
        to_text(&cleanup),
        message::err_cleanup(
            &expected,
            &message::err_cleanup_write(),
            &message::err_settings_external_change(),
        )
    );
}
